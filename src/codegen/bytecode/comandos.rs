use crate::ast;
use std::collections::{HashMap, HashSet};
use crate::library_loader::LibSimbolo;

use super::BytecodeGenerator;

impl<'a> BytecodeGenerator<'a> {
    pub(crate) fn generate_comando(&mut self, comando: &ast::Comando) {
        match comando {
            ast::Comando::DeclaracaoVar(nome, expr) => {
                let inferred = self.type_checker.get_expr_type(
                    expr,
                    &self.namespace_path,
                    self.current_class_name.as_ref(),
                    &self.var_tipos,
                );
                let (norm, _) = self
                    .type_checker
                    .normalize_tipo_ro(&inferred, &self.namespace_path);
                self.var_tipos.insert(nome.clone(), norm);
                self.generate_expressao(expr);
                self.bytecode_instructions
                    .push(format!("STORE_VAR {}", nome));
            }
            ast::Comando::DeclaracaoVariavel(tipo, nome, expr) => {
                let (norm_tipo, _) = self
                    .type_checker
                    .normalize_tipo_ro(tipo, &self.namespace_path);
                self.var_tipos.insert(nome.clone(), norm_tipo.clone());
                match expr {
                    Some(e) => self.generate_expressao_com_tipo(e, &norm_tipo),
                    None => self
                        .bytecode_instructions
                        .push("LOAD_CONST_NULL".to_string()),
                }
                self.bytecode_instructions
                    .push(format!("STORE_VAR {}", nome));
            }
            ast::Comando::Atribuicao(nome, expr) => {
                let mut is_prop = false;
                let mut target_tipo_opt: Option<ast::Tipo> = None;
                if let Some(class_name) = &self.current_class_name {
                    if let Some(class_info) = self.type_checker.classes.get(class_name) {
                        // Verifica as propriedades da classe atual e das classes pai
                        let mut current_class = Some(*class_info);
                        while let Some(class_decl) = current_class {
                            if let Some(p) = class_decl.propriedades.iter().find(|p| p.nome == *nome) {
                                is_prop = true;
                                target_tipo_opt = Some(
                                    self.type_checker
                                        .normalize_tipo_ro(&p.tipo, &self.namespace_path)
                                        .0,
                                );
                                break;
                            }
                            if let Some(f) = class_decl.campos.iter().find(|f| f.nome == *nome) {
                                is_prop = true;
                                target_tipo_opt = Some(
                                    self.type_checker
                                        .normalize_tipo_ro(&f.tipo, &self.namespace_path)
                                        .0,
                                );
                                break;
                            }
                            current_class =
                                class_decl.classe_pai.as_ref().and_then(|parent_tipo| {
                                    let base = match parent_tipo {
                                        ast::Tipo::Classe(n) => n.as_str(),
                                        ast::Tipo::Aplicado { nome, .. } => nome.as_str(),
                                        _ => return None,
                                    };
                                    let fqn = self
                                        .type_checker
                                        .resolver_nome_classe(base, &self.namespace_path);
                                    self.type_checker.classes.get(&fqn).copied()
                                });
                        }
                    }
                }

                if is_prop {
                    self.bytecode_instructions
                        .push(format!("LOAD_VAR {}", "este")); // Empilha 'este'
                    if let Some(ref t) = target_tipo_opt {
                        self.generate_expressao_com_tipo(expr, t);
                    } else {
                        self.generate_expressao(expr);
                    }
                    self.bytecode_instructions
                        .push(format!("SET_PROPERTY {}", nome));
                    self.bytecode_instructions.push("POP".to_string()); // Remove o objeto da pilha
                } else {
                    let var_tipo = self.var_tipos.get(nome).cloned();
                    if let Some(ref t) = var_tipo {
                        self.generate_expressao_com_tipo(expr, t);
                    } else {
                        self.generate_expressao(expr);
                    }
                    self.bytecode_instructions
                        .push(format!("STORE_VAR {}", nome));
                }
            }
            ast::Comando::Imprima(expr) => {
                self.generate_expressao(expr);
                self.bytecode_instructions.push("PRINT".to_string());
            }
            ast::Comando::Bloco(comandos) => {
                // Adicionado: Bloco de comandos
                for cmd in comandos {
                    self.generate_comando(cmd);
                }
            }

            // Adicionado: Comando 'enquanto'
            ast::Comando::Enquanto(condicao, corpo) => {
                let loop_start_ip = self.bytecode_instructions.len(); // Ponto de início do loop

                self.generate_expressao(condicao); // Gera código para a condição
                let jump_if_false_placeholder_ip = self.bytecode_instructions.len();
                self.bytecode_instructions
                    .push("JUMP_IF_FALSE 0".to_string()); // Placeholder para o salto para o final do loop

                self.generate_comando(corpo); // Gera código para o corpo do loop

                self.bytecode_instructions
                    .push(format!("JUMP {}", loop_start_ip)); // Salta de volta para o início da condição

                let loop_end_ip = self.bytecode_instructions.len(); // Ponto final do loop
                                                                    // Patching: Atualiza a instrução JUMP_IF_FALSE com o endereço real
                self.bytecode_instructions[jump_if_false_placeholder_ip] =
                    format!("JUMP_IF_FALSE {}", loop_end_ip);
            }

            // Comando 'para' (for): init; condicao; passo
            ast::Comando::Para(init, condicao, passo, corpo) => {
                if let Some(init_cmd) = init {
                    self.generate_comando(init_cmd);
                    if matches!(**init_cmd, ast::Comando::Expressao(_)) {
                        self.bytecode_instructions.push("POP".to_string());
                    }
                }

                let loop_start_ip = self.bytecode_instructions.len();

                let mut jump_if_false_ip: Option<usize> = None;
                if let Some(cond) = condicao {
                    self.generate_expressao(cond);
                    jump_if_false_ip = Some(self.bytecode_instructions.len());
                    self.bytecode_instructions
                        .push("JUMP_IF_FALSE 0".to_string());
                }

                self.generate_comando(corpo);

                if let Some(passo_cmd) = passo {
                    self.generate_comando(passo_cmd);
                    if matches!(**passo_cmd, ast::Comando::Expressao(_)) {
                        self.bytecode_instructions.push("POP".to_string());
                    }
                }

                self.bytecode_instructions
                    .push(format!("JUMP {}", loop_start_ip));

                if let Some(jf_ip) = jump_if_false_ip {
                    let loop_end_ip = self.bytecode_instructions.len();
                    self.bytecode_instructions[jf_ip] =
                        format!("JUMP_IF_FALSE {}", loop_end_ip);
                }
            }

            // Adicionado: Comando 'se'
            ast::Comando::Se(condicao, bloco_if, bloco_else) => {
                self.generate_expressao(condicao);
                let jump_if_false_placeholder = self.bytecode_instructions.len();
                self.bytecode_instructions
                    .push("JUMP_IF_FALSE 0".to_string());

                self.generate_comando(bloco_if);

                if let Some(else_bloco) = bloco_else {
                    let jump_to_end_placeholder = self.bytecode_instructions.len();
                    self.bytecode_instructions.push("JUMP 0".to_string());

                    let else_start_pos = self.bytecode_instructions.len();
                    self.bytecode_instructions[jump_if_false_placeholder] =
                        format!("JUMP_IF_FALSE {}", else_start_pos);

                    self.generate_comando(else_bloco);

                    let end_pos = self.bytecode_instructions.len();
                    self.bytecode_instructions[jump_to_end_placeholder] =
                        format!("JUMP {}", end_pos);
                } else {
                    let end_pos = self.bytecode_instructions.len();
                    self.bytecode_instructions[jump_if_false_placeholder] =
                        format!("JUMP_IF_FALSE {}", end_pos);
                }
            }

            ast::Comando::CriarObjeto(var_nome, classe, argumentos_chamada) => {
                let nome_completo = self
                    .type_checker
                    .resolver_nome_classe(classe, &self.namespace_path);

                // Bloquear instanciação de classes abstratas no bytecode
                if let Some(cl_decl) = self.get_class_declaration(&nome_completo) {
                    if cl_decl.eh_abstrata {
                        panic!(
                            "Não é possível instanciar classe abstrata: {}",
                            nome_completo
                        );
                    }
                }

                for arg in argumentos_chamada {
                    self.generate_expressao(arg);
                }

                self.bytecode_instructions.push(format!(
                    "NEW_OBJECT {} {}",
                    nome_completo,
                    argumentos_chamada.len()
                ));
                self.bytecode_instructions
                    .push(format!("STORE_VAR {}", var_nome));
            }

            ast::Comando::AtribuirPropriedade(objeto_expr, prop_nome, expr)
            | ast::Comando::AtribuirCampo(objeto_expr, prop_nome, expr) => {
                self.generate_expressao(objeto_expr); // 1. Empilha o objeto
                if let Some(prop_tipo) = self.resolver_tipo_membro(objeto_expr, prop_nome) {
                    self.generate_expressao_com_tipo(expr, &prop_tipo);
                } else {
                    self.generate_expressao(expr); // 2. Empilha o valor
                }
                self.bytecode_instructions
                    .push(format!("SET_PROPERTY {}", prop_nome)); // 3. Executa a atribuição
                self.bytecode_instructions.push("POP".to_string()); // 4. Remove o objeto da pilha
            }
            ast::Comando::AtribuirIndice(alvo, idx, expr) => {
                if let ast::Expressao::Identificador(nome) = &**alvo {
                    // Arrays são valores imutáveis na VM: é preciso recarregar a
                    // variável com o array modificado retornado por SET_INDEX.
                    self.bytecode_instructions
                        .push(format!("LOAD_VAR {}", nome));
                    self.generate_expressao(idx);
                    self.generate_expressao(expr);
                    self.bytecode_instructions.push("SET_INDEX".to_string());
                    self.bytecode_instructions
                        .push(format!("STORE_VAR {}", nome));
                } else {
                    // pilha: alvo, índice, valor
                    self.generate_expressao(alvo);
                    self.generate_expressao(idx);
                    self.generate_expressao(expr);
                    self.bytecode_instructions.push("SET_INDEX".to_string());
                }
            }

            ast::Comando::ChamarMetodo(objeto_expr, metodo, argumentos) => {
                self.generate_chamada_metodo(objeto_expr, metodo, argumentos);
                self.bytecode_instructions.push("POP".to_string());
            }

            ast::Comando::Retorne(expr_opt) => {
                if let Some(expr) = expr_opt {
                    if let Some(ret_tipo) = self.current_return_type.clone() {
                        self.generate_expressao_com_tipo(expr, &ret_tipo);
                    } else {
                        self.generate_expressao(expr);
                    }
                } else {
                    self.bytecode_instructions
                        .push("LOAD_CONST_NULL".to_string());
                }
                // RETURN_UNWIND executa 'finalmente' pendentes antes de
                // retornar; sem handlers ativos equivale a RETURN.
                self.bytecode_instructions.push("RETURN_UNWIND".to_string());
            }

            ast::Comando::Expressao(e) => {
                self.generate_expressao(e);
                if matches!(e, ast::Expressao::ChamadaIndireta(..)) {
                    self.bytecode_instructions.push("POP".to_string());
                }
            }

            ast::Comando::AcessarCampo(obj, campo) => {
                self.bytecode_instructions
                    .push(format!("LOAD_VAR {}", obj));
                self.bytecode_instructions
                    .push(format!("GET_PROPERTY {}", campo));
                self.bytecode_instructions.push("POP".to_string());
            }

            ast::Comando::ParaCada { .. } => {
                // Normalmente o lowering já reescreveu este comando; este
                // braço cobre geradores instanciados diretamente.
                let mut lowered = comando.clone();
                crate::codegen::normalizar_comando_para_cada_unico(&mut lowered);
                self.generate_comando(&lowered);
            }

            ast::Comando::Tente {
                bloco,
                captures,
                bloco_finalmente,
            } => {
                // Layout emitido:
                //   TRY_BEGIN <fim> <dispatch> <finally>
                //   <bloco protegido>
                //   TRY_END
                //   JUMP <finally|fim>          ; fluxo normal
                //   <dispatch de captures>      ; só alcançado via exceção
                //   <bloco finally> FIM_FINALLY ; se houver
                //   <fim>
                let try_begin_pos = self.bytecode_instructions.len();
                let ex_var = format!("__por_do_sol_ex_{}", try_begin_pos);
                self.bytecode_instructions
                    .push("TRY_BEGIN 0 0 0".to_string());

                for cmd in bloco {
                    self.generate_comando(cmd);
                }

                // Índice do TRY_END = fim exclusivo da região protegida.
                let fim_ip = self.bytecode_instructions.len();
                self.bytecode_instructions.push("TRY_END".to_string());

                let salto_normal_pos = self.bytecode_instructions.len();
                self.bytecode_instructions.push("JUMP 0".to_string());

                let dispatch_ip = if captures.is_empty() {
                    0
                } else {
                    self.bytecode_instructions.len()
                };
                if !captures.is_empty() {
                    // A VM empilha a exceção uma única vez ao entrar no
                    // dispatch; guarda-a na variável oculta usada pelos
                    // testes de tipo, pelo binding e pelo relançamento.
                    self.bytecode_instructions
                        .push(format!("STORE_VAR {}", ex_var));
                }
                let mut patches_falha: Vec<usize> = Vec::new();
                let mut saltos_fim: Vec<usize> = Vec::new();
                for captura in captures {
                    // Testes falhos do capture anterior apontam para cá.
                    let teste_ip = self.bytecode_instructions.len();
                    for p in patches_falha.drain(..) {
                        self.bytecode_instructions[p] =
                            format!("JUMP_IF_FALSE {}", teste_ip);
                    }
                    self.bytecode_instructions
                        .push(format!("LOAD_VAR {}", ex_var));
                    let tipo_op = match &captura.tipo {
                        None => "*".to_string(),
                        Some(ast::Tipo::Classe(n)) => self
                            .type_checker
                            .resolver_nome_classe(n, &self.namespace_path),
                        Some(ast::Tipo::Aplicado { nome, .. }) => self
                            .type_checker
                            .resolver_nome_classe(nome, &self.namespace_path),
                        Some(_) => "*".to_string(),
                    };
                    self.bytecode_instructions
                        .push(format!("EXCEPTION_IS {}", tipo_op));
                    patches_falha.push(self.bytecode_instructions.len());
                    self.bytecode_instructions
                        .push("JUMP_IF_FALSE 0".to_string());
                    if let Some(nome) = &captura.nome {
                        self.bytecode_instructions
                            .push(format!("LOAD_VAR {}", ex_var));
                        self.bytecode_instructions
                            .push(format!("STORE_VAR {}", nome));
                    }
                    if let Some(filtro) = &captura.filtro {
                        self.generate_expressao(filtro);
                        patches_falha.push(self.bytecode_instructions.len());
                        self.bytecode_instructions
                            .push("JUMP_IF_FALSE 0".to_string());
                    }
                    // 'falhe;' dentro do corpo relança esta exceção.
                    self.capture_stack.push(ex_var.clone());
                    for cmd in &captura.corpo {
                        self.generate_comando(cmd);
                    }
                    self.capture_stack.pop();
                    saltos_fim.push(self.bytecode_instructions.len());
                    self.bytecode_instructions.push("JUMP 0".to_string());
                }
                if !captures.is_empty() {
                    // Nenhum capture correspondeu: relança. O unwind da
                    // VM executa o 'finalmente' deste 'tente' se existir.
                    let relanco_ip = self.bytecode_instructions.len();
                    for p in patches_falha.drain(..) {
                        self.bytecode_instructions[p] =
                            format!("JUMP_IF_FALSE {}", relanco_ip);
                    }
                    self.bytecode_instructions
                        .push(format!("LOAD_VAR {}", ex_var));
                    self.bytecode_instructions.push("THROW".to_string());
                }

                let finally_ip = if bloco_finalmente.is_some() {
                    self.bytecode_instructions.len()
                } else {
                    0
                };
                if let Some(finalmente) = bloco_finalmente {
                    for cmd in finalmente {
                        self.generate_comando(cmd);
                    }
                    self.bytecode_instructions
                        .push(format!("FIM_FINALLY {}", finally_ip));
                }
                let fim_geral_ip = self.bytecode_instructions.len();
                let destino_fim = if finally_ip != 0 {
                    finally_ip
                } else {
                    fim_geral_ip
                };

                self.bytecode_instructions[try_begin_pos] = format!(
                    "TRY_BEGIN {} {} {}",
                    fim_ip, dispatch_ip, finally_ip
                );
                self.bytecode_instructions[salto_normal_pos] =
                    format!("JUMP {}", destino_fim);
                for pos in saltos_fim {
                    self.bytecode_instructions[pos] = format!("JUMP {}", destino_fim);
                }
            }

            ast::Comando::Falhe(expr_opt) => {
                match expr_opt {
                    Some(e) => self.generate_expressao(e),
                    // 'falhe;' relança a exceção do capture mais interno.
                    None => match self.capture_stack.last() {
                        Some(var) => self
                            .bytecode_instructions
                            .push(format!("LOAD_VAR {}", var)),
                        None => self
                            .bytecode_instructions
                            .push("LOAD_CONST_NULL".to_string()),
                    },
                }
                // THROW embrulha texto em Excecao{tipo:"Erro"} e aceita
                // Valor::Excecao ou objetos de classes derivadas de Erro.
                self.bytecode_instructions.push("THROW".to_string());
            }

            // Para outros comandos não implementados, remova a linha de comentário e implemente se necessário
            _ => { /* Fazer nada ou adicionar tratamento para outros comandos */ }
        }
    }

}
