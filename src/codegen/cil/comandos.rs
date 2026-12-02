// src/codegen/cil/comandos.rs

use crate::ast;
use super::tipos::{sanitizar_identificador, tipo_para_cil};
use super::CilGenerator;

impl<'a> CilGenerator<'a> {
    /// Gera instruções CIL para um comando individual.
    pub fn generate_comando(&mut self, comando: &ast::Comando, code: &mut String) {
        match comando {
            ast::Comando::DeclaracaoVar(nome, expr) => {
                let tipo = self.generate_expressao(expr, code);
                let idx = self.registrar_var_local(nome, tipo);
                self.emit_stloc(code, idx);
            }
            ast::Comando::DeclaracaoVariavel(tipo, nome, init) => {
                let tipo_resolvido = self.resolver_tipo(tipo);
                let idx = self.registrar_var_local(nome, tipo_resolvido);
                if let Some(expr) = init {
                    let _ = self.generate_expressao(expr, code);
                    self.emit_stloc(code, idx);
                }
            }
            ast::Comando::Atribuicao(nome, expr) => {
                // 1. Variável local
                if let Some((idx, _)) = self.obter_var_local(nome) {
                    let _ = self.generate_expressao(expr, code);
                    self.emit_stloc(code, idx);
                    return;
                }

                // 2. Parâmetro
                if let Some((idx, _)) = self.obter_parametro(nome) {
                    let _ = self.generate_expressao(expr, code);
                    self.emit_starg(code, idx);
                    return;
                }

                // 3. Propriedade ou campo da classe atual
                if let Some(ref class_fqn) = self.classe_atual.clone() {
                    if let Some(tipo_prop) = self.obter_tipo_propriedade(class_fqn, nome) {
                        code.push_str("    ldarg.0\n");
                        let _ = self.generate_expressao(expr, code);
                        let tipo_cil = tipo_para_cil(&tipo_prop);
                        code.push_str(&format!(
                            "    callvirt instance void {}::set_{}({})\n",
                            sanitizar_identificador(class_fqn),
                            sanitizar_identificador(nome),
                            tipo_cil
                        ));
                        return;
                    }

                    if let Some(tipo_campo) = self.obter_tipo_campo(class_fqn, nome) {
                        code.push_str("    ldarg.0\n");
                        let _ = self.generate_expressao(expr, code);
                        let tipo_cil = tipo_para_cil(&tipo_campo);
                        code.push_str(&format!(
                            "    stfld {} {}::{}\n",
                            tipo_cil,
                            sanitizar_identificador(class_fqn),
                            sanitizar_identificador(nome)
                        ));
                        return;
                    }
                }

                // Fallback: registra como variável local caso não exista
                let tipo = self.generate_expressao(expr, code);
                let idx = self.registrar_var_local(nome, tipo);
                self.emit_stloc(code, idx);
            }
            ast::Comando::AtribuirPropriedade(alvo, prop, expr) => {
                let tipo_alvo = self.generate_expressao(alvo, code);
                let tipo_expr = self.generate_expressao(expr, code);
                let class_name = match tipo_alvo {
                    ast::Tipo::Classe(ref fqn) => self.type_checker.resolver_nome_classe(fqn, &self.namespace_path),
                    _ => self.classe_atual.clone().unwrap_or_else(|| "Principal".to_string()),
                };
                // Membros de `Sistema.Erros.*` mapeados para a BCL: `Codigo`
                // vira `HResult`; `Mensagem`/`Pilha` não têm setter na BCL
                // (`Message`/`StackTrace` são somente leitura) — o valor é
                // descartado para manter a pilha balanceada.
                if super::tipos::cil_excecao_bcl(&class_name).is_some() {
                    match prop.as_str() {
                        "Codigo" if class_name == "Sistema.Erros.ErroIo" => {
                            code.push_str("    conv.i4\n");
                            code.push_str(
                                "    callvirt instance void [System.Runtime]System.Exception::set_HResult(int32)\n",
                            );
                            return;
                        }
                        "Mensagem" | "Pilha" => {
                            code.push_str("    pop\n    pop\n");
                            return;
                        }
                        _ => {}
                    }
                }
                if let Some((tipo_prop, dono)) = self.obter_tipo_propriedade_e_dono(&class_name, prop) {
                    let dono_cil = sanitizar_identificador(&dono);
                    let tipo_cil = tipo_para_cil(&tipo_prop);
                    code.push_str(&format!(
                        "    callvirt instance void {}::set_{}({})\n",
                        dono_cil,
                        sanitizar_identificador(prop),
                        tipo_cil
                    ));
                } else if let Some((tipo_campo, dono)) = self.obter_tipo_campo_e_dono(&class_name, prop) {
                    let dono_cil = sanitizar_identificador(&dono);
                    let tipo_cil = tipo_para_cil(&tipo_campo);
                    code.push_str(&format!(
                        "    stfld {} {}::{}\n",
                        tipo_cil,
                        dono_cil,
                        sanitizar_identificador(prop)
                    ));
                } else {
                    let class_cil = sanitizar_identificador(&class_name);
                    let tipo_cil = tipo_para_cil(&tipo_expr);
                    code.push_str(&format!(
                        "    callvirt instance void {}::set_{}({})\n",
                        class_cil,
                        sanitizar_identificador(prop),
                        tipo_cil
                    ));
                }
            }
            ast::Comando::AtribuirCampo(alvo, campo, expr) => {
                let tipo_alvo = self.generate_expressao(alvo, code);
                let tipo_expr = self.generate_expressao(expr, code);
                let class_name = match tipo_alvo {
                    ast::Tipo::Classe(ref fqn) => self.type_checker.resolver_nome_classe(fqn, &self.namespace_path),
                    _ => self.classe_atual.clone().unwrap_or_else(|| "Principal".to_string()),
                };
                if let Some((tipo_campo, dono)) = self.obter_tipo_campo_e_dono(&class_name, campo) {
                    let dono_cil = sanitizar_identificador(&dono);
                    let tipo_cil = tipo_para_cil(&tipo_campo);
                    code.push_str(&format!(
                        "    stfld {} {}::{}\n",
                        tipo_cil,
                        dono_cil,
                        sanitizar_identificador(campo)
                    ));
                } else if let Some((tipo_prop, dono)) = self.obter_tipo_propriedade_e_dono(&class_name, campo) {
                    let dono_cil = sanitizar_identificador(&dono);
                    let tipo_cil = tipo_para_cil(&tipo_prop);
                    code.push_str(&format!(
                        "    callvirt instance void {}::set_{}({})\n",
                        dono_cil,
                        sanitizar_identificador(campo),
                        tipo_cil
                    ));
                } else {
                    let class_cil = sanitizar_identificador(&class_name);
                    let tipo_cil = tipo_para_cil(&tipo_expr);
                    code.push_str(&format!(
                        "    stfld {} {}::{}\n",
                        tipo_cil,
                        class_cil,
                        sanitizar_identificador(campo)
                    ));
                }
            }
            ast::Comando::AtribuirIndice(alvo, idx, expr) => {
                let tipo_alvo = self.generate_expressao(alvo, code);
                let _ = self.generate_expressao(idx, code);
                code.push_str("    conv.i4\n");
                let tipo_expr = self.generate_expressao(expr, code);
                let tipo_elem = match tipo_alvo {
                    ast::Tipo::Lista(t) => *t,
                    _ => tipo_expr,
                };
                let elem_cil = tipo_para_cil(&tipo_elem);
                code.push_str(&format!("    stelem {}\n", elem_cil));
            }
            ast::Comando::Imprima(expr) => {
                let tipo = self.generate_expressao(expr, code);
                match tipo {
                    ast::Tipo::Inteiro => {
                        code.push_str("    call void [System.Console]System.Console::WriteLine(int64)\n");
                    }
                    ast::Tipo::Texto => {
                        code.push_str("    call void [System.Console]System.Console::WriteLine(string)\n");
                    }
                    ast::Tipo::Booleano => {
                        code.push_str("    call void [System.Console]System.Console::WriteLine(bool)\n");
                    }
                    ast::Tipo::Flutuante => {
                        code.push_str("    call void [System.Console]System.Console::WriteLine(float32)\n");
                    }
                    ast::Tipo::Duplo => {
                        code.push_str("    call void [System.Console]System.Console::WriteLine(float64)\n");
                    }
                    ast::Tipo::Decimal => {
                        code.push_str("    call void [System.Console]System.Console::WriteLine(valuetype [System.Runtime]System.Decimal)\n");
                    }
                    _ => {
                        let tipo_cil = tipo_para_cil(&tipo);
                        code.push_str(&format!("    box {}\n", tipo_cil));
                        code.push_str("    call void [System.Console]System.Console::WriteLine(object)\n");
                    }
                }
            }
            ast::Comando::Se(cond, bloco_se, bloco_senao) => {
                let _ = self.generate_expressao(cond, code);
                let lbl_else = self.novo_label("IL_ELSE");
                let lbl_end = self.novo_label("IL_END");

                if let Some(ref senao) = bloco_senao {
                    code.push_str(&format!("    brfalse {}\n", lbl_else));
                    self.generate_comando(bloco_se, code);
                    code.push_str(&format!("    br {}\n", lbl_end));
                    code.push_str(&format!("{}:\n", lbl_else));
                    self.generate_comando(senao, code);
                    code.push_str(&format!("{}:\n", lbl_end));
                } else {
                    code.push_str(&format!("    brfalse {}\n", lbl_end));
                    self.generate_comando(bloco_se, code);
                    code.push_str(&format!("{}:\n", lbl_end));
                }
            }
            ast::Comando::Enquanto(cond, corpo) => {
                let lbl_start = self.novo_label("IL_WHILE_START");
                let lbl_end = self.novo_label("IL_WHILE_END");

                code.push_str(&format!("{}:\n", lbl_start));
                let _ = self.generate_expressao(cond, code);
                code.push_str(&format!("    brfalse {}\n", lbl_end));
                self.generate_comando(corpo, code);
                code.push_str(&format!("    br {}\n", lbl_start));
                code.push_str(&format!("{}:\n", lbl_end));
            }
            ast::Comando::ParaCada { .. } => {
                // Normalmente o lowering já reescreveu este comando; este
                // braço cobre geradores instanciados diretamente.
                let mut lowered = comando.clone();
                crate::codegen::normalizar_comando_para_cada_unico(&mut lowered);
                self.generate_comando(&lowered, code);
            }
            ast::Comando::Para(init, cond, passo, corpo) => {
                if let Some(i) = init {
                    self.generate_comando(i, code);
                }
                let lbl_start = self.novo_label("IL_FOR_START");
                let lbl_end = self.novo_label("IL_FOR_END");
                let lbl_step = self.novo_label("IL_FOR_STEP");

                code.push_str(&format!("{}:\n", lbl_start));
                if let Some(c) = cond {
                    let _ = self.generate_expressao(c, code);
                    code.push_str(&format!("    brfalse {}\n", lbl_end));
                }
                self.generate_comando(corpo, code);
                code.push_str(&format!("{}:\n", lbl_step));
                if let Some(p) = passo {
                    self.generate_comando(p, code);
                }
                code.push_str(&format!("    br {}\n", lbl_start));
                code.push_str(&format!("{}:\n", lbl_end));
            }
            ast::Comando::Bloco(comandos) => {
                for cmd in comandos {
                    self.generate_comando(cmd, code);
                }
            }
            ast::Comando::Retorne(expr_opt) => {
                if self.eh_em_finalmente > 0 {
                    panic!("'retorne' dentro de 'finalmente' não é suportado pelo backend CIL (IL não permite 'ret' em handler finally)");
                }
                if self.eh_dentro_regiao > 0 {
                    // `ret` é inválido dentro de `.try`/`catch`: guarda o valor
                    // num local pendente e sai da região com `leave` para o
                    // epílogo do método (que executa os `finally` pendentes).
                    let lbl = match self.eh_ret_label.clone() {
                        Some(l) => l,
                        None => {
                            let l = self.novo_label("IL_EH_RET");
                            self.eh_ret_label = Some(l.clone());
                            l
                        }
                    };
                    if let Some(expr) = expr_opt {
                        let _ = self.generate_expressao(expr, code);
                        if self.eh_pendret_idx.is_none()
                            && self.eh_metodo_retorno != ast::Tipo::Vazio
                        {
                            let nome = self.novo_label("__porsol_pendret");
                            let idx = self
                                .registrar_var_local(&nome, self.eh_metodo_retorno.clone());
                            self.eh_pendret_idx = Some(idx);
                        }
                        if let Some(idx) = self.eh_pendret_idx {
                            self.emit_stloc(code, idx);
                        } else {
                            code.push_str("    pop\n");
                        }
                    }
                    code.push_str(&format!("    leave {}\n", lbl));
                } else {
                    if let Some(expr) = expr_opt {
                        let _ = self.generate_expressao(expr, code);
                    }
                    code.push_str("    ret\n");
                }
            }
            ast::Comando::Expressao(expr) => {
                let tipo = self.generate_expressao(expr, code);
                if tipo != ast::Tipo::Vazio {
                    code.push_str("    pop\n");
                }
            }
            ast::Comando::CriarObjeto(var_nome, classe, args) => {
                let expr_novo = ast::Expressao::NovoObjeto(ast::Tipo::Classe(classe.clone()), args.clone());
                let tipo = self.generate_expressao(&expr_novo, code);
                let idx = self.registrar_var_local(var_nome, tipo);
                self.emit_stloc(code, idx);
            }
            ast::Comando::ChamarMetodo(alvo, metodo, args) => {
                let expr_chama = ast::Expressao::ChamadaMetodo(alvo.clone(), metodo.clone(), args.clone());
                let tipo = self.generate_expressao(&expr_chama, code);
                if tipo != ast::Tipo::Vazio {
                    code.push_str("    pop\n");
                }
            }
            ast::Comando::AcessarCampo(_, _) => {}
            ast::Comando::Tente {
                bloco,
                captures,
                bloco_finalmente,
            } => {
                self.generate_tente(bloco, captures, bloco_finalmente, code);
            }
            ast::Comando::Falhe(expr) => {
                self.generate_falhe(expr, code);
            }
        }
    }

    /// Indica se o código emitido termina o fluxo (sem fallthrough),
    /// isto é, a última instrução efetiva é `ret`, `throw`, `leave`,
    /// `br`/`br.s` incondicional ou `endfinally`/`endfault`.
    fn cil_termina(code: &str) -> bool {
        for linha in code.lines().rev() {
            let t = linha.trim();
            if t.is_empty() || t.ends_with(':') || t.starts_with("//") {
                continue;
            }
            return t == "ret"
                || t == "throw"
                || t.starts_with("leave")
                || t == "br"
                || t.starts_with("br.s")
                || t == "endfinally"
                || t == "endfault";
        }
        false
    }

    /// Codegen de `tente { ... } capture (...) { ... } finalmente { ... }`.
    ///
    /// Emite a forma de blocos do ILASM (a forma por labels não é aceita
    /// pelo ilasm para cláusulas `finally`):
    ///
    /// ```text
    /// // só capture:
    /// .try { <bloco> leave Lend } catch [System.Runtime]System.Exception { ... }
    /// // só finally:
    /// .try { <bloco> leave Lend } finally { <finally> endfinally }
    /// // capture + finally (finally precisa proteger try E catches):
    /// .try {
    ///   .try { <bloco> leave Lend } catch [System.Runtime]System.Exception { ... }
    /// } finally { <finally> endfinally }
    /// Lend:
    /// ```
    ///
    /// O `catch` único captura `System.Exception` (toda exceção Por do Sol
    /// estende `System.Exception` no CIL) e o dispatch por tipo usa `isinst`,
    /// o que preserva a semântica C#: filtro `quando` falso tenta o próximo
    /// `capture` e exceção sem capture correspondente é relançada. Quando há
    /// `finally`, ele é emitido como região externa para que também execute
    /// se um `capture` lançar exceção (o ilasm não estende a cláusula
    /// `finally` sobre os handlers `catch` na forma `.try{}catch{}finally{}`).
    fn generate_tente(
        &mut self,
        bloco: &[ast::Comando],
        captures: &[ast::CaptureExcecao],
        bloco_finalmente: &Option<Vec<ast::Comando>>,
        code: &mut String,
    ) {
        let lbl_end = self.novo_label("IL_EH_END");
        let tem_finally = bloco_finalmente.is_some();
        let aninhar_finally = tem_finally && !captures.is_empty();

        // Local oculto que recebe a exceção entregue ao handler.
        let exc_nome = self.novo_label("__porsol_exc");
        let exc_idx = self.registrar_var_local(&exc_nome, ast::Tipo::Objeto);

        if aninhar_finally {
            // Região externa cuja única função é hospedar o `finally`,
            // protegendo o try interno e todos os handlers de capture.
            code.push_str("    .try {\n");
        }

        code.push_str("    .try {\n");
        // Corpo protegido (`ret` é inválido aqui: `retorne` vira leave+pendente).
        self.eh_dentro_regiao += 1;
        for cmd in bloco {
            self.generate_comando(cmd, code);
        }
        self.eh_dentro_regiao -= 1;
        if !Self::cil_termina(code) {
            code.push_str(&format!("    leave {}\n", lbl_end));
        }
        code.push_str("    }\n");

        // Handler de captura (só emitido se houver `capture`).
        if !captures.is_empty() {
            code.push_str("    catch [System.Runtime]System.Exception {\n");
            // No início do handler a exceção está no topo da pilha.
            self.emit_stloc(code, exc_idx);
            self.eh_capture_stack.push(exc_idx);
            for captura in captures {
                self.generate_capture_cil(captura, exc_idx, &lbl_end, code);
            }
            self.eh_capture_stack.pop();
            // Nenhum capture casou: relança a exceção original.
            self.emit_ldloc(code, exc_idx);
            code.push_str("    throw\n");
            code.push_str("    }\n");
        }

        // Handler de finally. Quando aninhado, o `}` que fecha o `.try`
        // externo precisa vir antes do `finally` para que o ilasm o vincule
        // à região externa (e não ao try/catch interno).
        if let Some(corpo_finalmente) = bloco_finalmente {
            if aninhar_finally {
                code.push_str("    }\n");
            }
            code.push_str("    finally {\n");
            self.eh_em_finalmente += 1;
            for cmd in corpo_finalmente {
                self.generate_comando(cmd, code);
            }
            self.eh_em_finalmente -= 1;
            code.push_str("    endfinally\n");
            code.push_str("    }\n");
        }

        code.push_str(&format!("{}:\n", lbl_end));
    }

    /// Emite o dispatch de um único `capture` dentro do handler de exceção.
    /// Captures são avaliados em ordem; o primeiro cujo tipo casa (via
    /// `isinst`, o que inclui subtipos) e cujo filtro `quando` é verdadeiro
    /// executa o corpo.
    fn generate_capture_cil(
        &mut self,
        captura: &ast::CaptureExcecao,
        exc_idx: usize,
        lbl_end: &str,
        code: &mut String,
    ) {
        let lbl_skip = self.novo_label("IL_EH_SKIP");

        // Tipo CIL do capture para o teste `isinst` (ex.: "class ErroDivisao").
        let tipo_cil = captura
            .tipo
            .as_ref()
            .map(|t| tipo_para_cil(&self.resolver_tipo(t)));

        // Binding do capture. Registra direto em `local_vars` (sem dedup por
        // nome) para que captures irmãos com o mesmo nome (`e`) recebam slots
        // distintos — `obter_var_local` usa `rposition`, então o corpo vê o
        // binding mais interno.
        let cap_idx = captura.nome.as_ref().map(|nome| {
            let tipo = captura
                .tipo
                .as_ref()
                .map(|t| self.resolver_tipo(t))
                .unwrap_or(ast::Tipo::Objeto);
            let i = self.local_vars.len();
            self.local_vars.push((nome.clone(), tipo));
            i
        });

        if let Some(tc) = &tipo_cil {
            self.emit_ldloc(code, exc_idx);
            code.push_str(&format!("    isinst {}\n", tc));
            if let Some(ci) = cap_idx {
                code.push_str("    dup\n");
                self.emit_stloc(code, ci);
            }
            code.push_str(&format!("    brfalse {}\n", lbl_skip));
        } else if let Some(ci) = cap_idx {
            // `capture` sem tipo: casa com qualquer exceção.
            self.emit_ldloc(code, exc_idx);
            self.emit_stloc(code, ci);
        }

        if let Some(filtro) = &captura.filtro {
            let _ = self.generate_expressao(filtro, code);
            code.push_str(&format!("    brfalse {}\n", lbl_skip));
        }

        // Corpo roda dentro do `.catch`, onde `ret` também é inválido:
        // `retorne` aqui usa o mesmo mecanismo de retorno pendente.
        self.eh_dentro_regiao += 1;
        for cmd in &captura.corpo {
            self.generate_comando(cmd, code);
        }
        self.eh_dentro_regiao -= 1;
        if !Self::cil_termina(code) {
            code.push_str(&format!("    leave {}\n", lbl_end));
        }
        code.push_str(&format!("{}:\n", lbl_skip));
    }

    /// `falhe <expr>` / `falhe;` / `falhe e`.
    fn generate_falhe(&mut self, expr_opt: &Option<ast::Expressao>, code: &mut String) {
        match expr_opt {
            None => {
                // `falhe;` relança a exceção do capture mais interno.
                match self.eh_capture_stack.last() {
                    Some(&idx) => {
                        self.emit_ldloc(code, idx);
                        code.push_str("    throw\n");
                    }
                    None => panic!(
                        "'falhe;' sem exceção capturada ativa requer um 'capture' anterior"
                    ),
                }
            }
            Some(e) => {
                // Gera a expressão em buffer para saber o tipo antes de emitir.
                let mut tmp = String::new();
                let tipo = self.generate_expressao(e, &mut tmp);
                code.push_str(&tmp);
                if tipo == ast::Tipo::Texto {
                    // `falhe "texto"`: instancia a classe `Erro` com a mensagem.
                    self.emitir_newobj_erro(code);
                }
                code.push_str("    throw\n");
            }
        }
    }

    /// Emite `newobj` da classe `Erro` com a string de mensagem já no topo da
    /// pilha (parâmetro 0 do construtor). Se não existir classe `Erro`,
    /// instancia `System.Exception` diretamente.
    fn emitir_newobj_erro(&mut self, code: &mut String) {
        let erro_fqn = self
            .type_checker
            .classes
            .keys()
            .filter(|k| k.rsplit('.').next() == Some("Erro"))
            .min_by_key(|k| k.len())
            .cloned();

        let Some(fqn) = erro_fqn else {
            code.push_str(
                "    newobj instance void [System.Runtime]System.Exception::.ctor(string)\n",
            );
            return;
        };

        let decl = self.type_checker.classes.get(&fqn);
        // Construtor cujo primeiro parâmetro é `texto` (a mensagem).
        let ctor_string = decl.and_then(|d| {
            d.construtores.iter().find(|c| {
                c.parametros.first().map(|p| {
                    matches!(self.resolver_tipo(&p.tipo), ast::Tipo::Texto)
                }).unwrap_or(false)
            })
        });

        if let Some(ctor) = ctor_string {
            // A string já está na pilha (parâmetro 0); emite os defaults dos
            // parâmetros restantes antes do `newobj`.
            let mut defaults = String::new();
            for p in ctor.parametros.iter().skip(1) {
                match &p.valor_padrao {
                    Some(def) => {
                        let _ = self.generate_expressao(def, &mut defaults);
                    }
                    None => panic!("Construtor de 'Erro' incompatível com 'falhe <texto>'"),
                }
            }
            code.push_str(&defaults);
            let sig = ctor
                .parametros
                .iter()
                .map(|p| tipo_para_cil(&self.resolver_tipo(&p.tipo)))
                .collect::<Vec<_>>()
                .join(", ");
            code.push_str(&format!(
                "    newobj instance void {}::.ctor({})\n",
                sanitizar_identificador(&fqn),
                sig
            ));
            return;
        }

        // Fallback: construtor sem parâmetros + atribui `Mensagem`.
        let Some(d) = decl else {
            code.push_str(
                "    newobj instance void [System.Runtime]System.Exception::.ctor(string)\n",
            );
            return;
        };
        let tem_default = d.construtores.is_empty()
            || d.construtores.iter().any(|c| c.parametros.is_empty());
        if !tem_default {
            panic!("Construtor de 'Erro' incompatível com 'falhe <texto>'");
        }

        // Guarda a mensagem num local temporário.
        let msg_nome = self.novo_label("__porsol_msg");
        let msg_idx = self.registrar_var_local(&msg_nome, ast::Tipo::Texto);
        self.emit_stloc(code, msg_idx);
        code.push_str(&format!(
            "    newobj instance void {}::.ctor()\n",
            sanitizar_identificador(&fqn)
        ));
        if let Some(prop) = d.propriedades.iter().find(|p| p.nome == "Mensagem") {
            let tipo_prop = tipo_para_cil(&self.resolver_tipo(&prop.tipo));
            code.push_str("    dup\n");
            self.emit_ldloc(code, msg_idx);
            code.push_str(&format!(
                "    callvirt instance void {}::set_Mensagem({})\n",
                sanitizar_identificador(&fqn),
                tipo_prop
            ));
        }
    }
}

