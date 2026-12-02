use crate::ast;
use std::fmt;
use super::BytecodeGenerator;
use crate::library_loader::LibSimbolo;

impl fmt::Display for ast::Expressao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ast::Expressao::Identificador(s) => write!(f, "{}", s),
            ast::Expressao::Este => write!(f, "este"),
            _ => write!(f, "<expressao>"),
        }
    }
}

pub fn get_expr_name(expr: &ast::Expressao) -> Option<String> {
    match expr {
        ast::Expressao::Identificador(s) => Some(s.clone()),
        ast::Expressao::Este => Some("este".to_string()),
        _ => None,
    }
}

enum MembroClasseInfo {
    CampoOuProp { tipo: ast::Tipo, eh_estatico: bool, owner_fqn: String },
    Metodo { owner_fqn: String, eh_estatico: bool },
}

impl<'a> BytecodeGenerator<'a> {
    pub(crate) fn is_string_expr(expr: &ast::Expressao) -> bool {
        use ast::{Expressao as E, OperadorAritmetico as OA};
        match expr {
            E::Texto(_) | E::StringInterpolada(_) => true,
            E::Aritmetica(OA::Soma, l, r) => Self::is_string_expr(l) || Self::is_string_expr(r),
            _ => false,
        }
    }

    pub(crate) fn eh_tipo_delegado(&self, tipo: &ast::Tipo) -> bool {
        let (norm, _) = self
            .type_checker
            .normalize_tipo_ro(tipo, &self.namespace_path);
        matches!(norm, ast::Tipo::Delegado(_) | ast::Tipo::Funcao(_, _))
    }

    fn buscar_membro_em_hierarquia(&self, class_fqn: &str, membro: &str) -> Option<MembroClasseInfo> {
        let mut curr_fqn = Some(class_fqn.to_string());
        let mut visited = 0;
        while let Some(fqn) = curr_fqn {
            visited += 1;
            if visited > 64 {
                break;
            }
            let Some(class_decl) = self.type_checker.classes.get(&fqn).copied() else {
                break;
            };
            if let Some(p) = class_decl.propriedades.iter().find(|p| p.nome == membro) {
                let (norm, _) = self
                    .type_checker
                    .normalize_tipo_ro(&p.tipo, &self.namespace_path);
                return Some(MembroClasseInfo::CampoOuProp {
                    tipo: norm,
                    eh_estatico: p.eh_estatica,
                    owner_fqn: fqn,
                });
            }
            if let Some(f) = class_decl.campos.iter().find(|f| f.nome == membro) {
                let (norm, _) = self
                    .type_checker
                    .normalize_tipo_ro(&f.tipo, &self.namespace_path);
                return Some(MembroClasseInfo::CampoOuProp {
                    tipo: norm,
                    eh_estatico: f.eh_estatica,
                    owner_fqn: fqn,
                });
            }
            if let Some(m) = class_decl.metodos.iter().find(|m| m.nome == membro) {
                return Some(MembroClasseInfo::Metodo {
                    owner_fqn: fqn,
                    eh_estatico: m.eh_estatica,
                });
            }
            curr_fqn = class_decl.classe_pai.as_ref().and_then(|parent_tipo| {
                let base = match parent_tipo {
                    ast::Tipo::Classe(n) => n.as_str(),
                    ast::Tipo::Aplicado { nome, .. } => nome.as_str(),
                    _ => return None,
                };
                Some(
                    self.type_checker
                        .resolver_nome_classe(base, &self.namespace_path),
                )
            });
        }
        None
    }

    pub(crate) fn resolver_tipo_membro(
        &self,
        obj_expr: &ast::Expressao,
        membro: &str,
    ) -> Option<ast::Tipo> {
        let obj_tipo = self.type_checker.get_expr_type(
            obj_expr,
            &self.namespace_path,
            self.current_class_name.as_ref(),
            &self.var_tipos,
        );
        let (norm_obj, _) = self
            .type_checker
            .normalize_tipo_ro(&obj_tipo, &self.namespace_path);
        let class_name = match norm_obj {
            ast::Tipo::Classe(n) => n,
            ast::Tipo::Aplicado { nome, .. } => nome,
            _ => return None,
        };
        let fqn = self
            .type_checker
            .resolver_nome_classe(&class_name, &self.namespace_path);
        match self.buscar_membro_em_hierarquia(&fqn, membro) {
            Some(MembroClasseInfo::CampoOuProp { tipo, .. }) => Some(tipo),
            _ => None,
        }
    }

    fn buscar_declaracao_funcao_em_lista(
        &self,
        decls: &'a [ast::Declaracao],
        ns_atual: &str,
        func_fqn: &str,
    ) -> Option<&'a ast::DeclaracaoFuncao> {
        for decl in decls {
            match decl {
                ast::Declaracao::DeclaracaoFuncao(f) => {
                    let fqn = if ns_atual.is_empty() {
                        f.nome.clone()
                    } else {
                        format!("{}.{}", ns_atual, f.nome)
                    };
                    if fqn == func_fqn || (ns_atual.is_empty() && f.nome == func_fqn) {
                        return Some(f);
                    }
                }
                ast::Declaracao::DeclaracaoNamespace(ns) => {
                    let sub_ns = if ns_atual.is_empty() {
                        ns.nome.clone()
                    } else {
                        format!("{}.{}", ns_atual, ns.nome)
                    };
                    if let Some(f) =
                        self.buscar_declaracao_funcao_em_lista(&ns.declaracoes, &sub_ns, func_fqn)
                    {
                        return Some(f);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn buscar_declaracao_funcao(&self, func_fqn: &str) -> Option<&'a ast::DeclaracaoFuncao> {
        if let Some(f) =
            self.buscar_declaracao_funcao_em_lista(&self.root_programa.declaracoes, "", func_fqn)
        {
            return Some(f);
        }
        for ns in &self.root_programa.namespaces {
            if let Some(f) = self.buscar_declaracao_funcao_em_lista(
                &ns.declaracoes,
                &ns.nome,
                func_fqn,
            ) {
                return Some(f);
            }
        }
        None
    }

    pub(crate) fn assinatura_parametros_chamada(&self, tipo: &ast::Tipo) -> Option<Vec<ast::Tipo>> {
        let (norm, _) = self
            .type_checker
            .normalize_tipo_ro(tipo, &self.namespace_path);
        match norm {
            ast::Tipo::Delegado(fqn) => self
                .type_checker
                .assinatura_delegado(&fqn)
                .map(|(ps, _)| ps),
            ast::Tipo::Funcao(ps, _) => Some(ps),
            _ => None,
        }
    }

    fn emit_args_com_assinatura(
        &mut self,
        argumentos: &[ast::Expressao],
        param_tipos: Option<&[ast::Tipo]>,
    ) {
        for (i, arg) in argumentos.iter().enumerate() {
            if let Some(pt) = param_tipos.and_then(|ps| ps.get(i)) {
                self.generate_expressao_com_tipo(arg, pt);
            } else {
                self.generate_expressao(arg);
            }
        }
    }

    pub(crate) fn generate_expressao_com_tipo(
        &mut self,
        expr: &ast::Expressao,
        expected_tipo: &ast::Tipo,
    ) {
        if self.eh_tipo_delegado(expected_tipo) {
            match expr {
                ast::Expressao::Identificador(nome) => {
                    let is_local = self.var_tipos.contains_key(nome)
                        || self
                            .current_params
                            .as_ref()
                            .is_some_and(|p| p.contains(nome));
                    if !is_local {
                        if let Some(class_fqn) = self.current_class_name.clone() {
                            if let Some(MembroClasseInfo::Metodo {
                                owner_fqn,
                                eh_estatico,
                            }) = self.buscar_membro_em_hierarquia(&class_fqn, nome)
                            {
                                if eh_estatico {
                                    self.bytecode_instructions.push(format!(
                                        "MAKE_STATIC_DELEGATE {} {}",
                                        owner_fqn, nome
                                    ));
                                } else {
                                    self.bytecode_instructions
                                        .push("LOAD_VAR este".to_string());
                                    self.bytecode_instructions
                                        .push(format!("MAKE_INSTANCE_DELEGATE {}", nome));
                                }
                                return;
                            }
                        }
                        let func_fqn = self
                            .type_checker
                            .resolver_nome_funcao(nome, &self.namespace_path);
                        if self.buscar_declaracao_funcao(&func_fqn).is_some() {
                            let is_campo = self
                                .current_class_name
                                .as_ref()
                                .and_then(|c| self.buscar_membro_em_hierarquia(c, nome))
                                .is_some();
                            if !is_campo {
                                self.bytecode_instructions
                                    .push(format!("MAKE_FUNC_DELEGATE {}", func_fqn));
                                return;
                            }
                        }
                    }
                }
                ast::Expressao::AcessoMembro(obj_expr, membro) => {
                    if let ast::Expressao::Identificador(cls_name) = &**obj_expr {
                        let is_local = self.var_tipos.contains_key(cls_name)
                            || self
                                .current_params
                                .as_ref()
                                .is_some_and(|p| p.contains(cls_name));
                        if !is_local {
                            let cls_fqn = self
                                .type_checker
                                .resolver_nome_classe(cls_name, &self.namespace_path);
                            if let Some(MembroClasseInfo::Metodo {
                                owner_fqn,
                                eh_estatico: true,
                            }) = self.buscar_membro_em_hierarquia(&cls_fqn, membro)
                            {
                                self.bytecode_instructions.push(format!(
                                    "MAKE_STATIC_DELEGATE {} {}",
                                    owner_fqn, membro
                                ));
                                return;
                            }
                        }
                    }
                    if self.resolver_tipo_membro(obj_expr, membro).is_none() {
                        self.generate_expressao(obj_expr);
                        self.bytecode_instructions
                            .push(format!("MAKE_INSTANCE_DELEGATE {}", membro));
                        return;
                    }
                }
                _ => {}
            }
        }
        self.generate_expressao(expr);
    }

    pub(crate) fn generate_expressao(&mut self, expr: &ast::Expressao) {
        match expr {
            ast::Expressao::Texto(s) => {
                // Emite com aspas para preservar espaços
                let escaped = super::util::escapar_texto_bytecode(s);
                self.bytecode_instructions
                    .push(format!("LOAD_CONST_STR \"{}\"", escaped));
            }
            ast::Expressao::Inteiro(n) => self
                .bytecode_instructions
                .push(format!("LOAD_CONST_INT {}", n)),
            ast::Expressao::Booleano(b) => self
                .bytecode_instructions
                .push(format!("LOAD_CONST_BOOL {}", b)),
            // Suporte a literais flutuante e duplo
            ast::Expressao::FlutuanteLiteral(lit) => {
                let s = lit.trim_end_matches('f').trim_end_matches('F');
                self.bytecode_instructions
                    .push(format!("LOAD_CONST_FLOAT {}", s));
            }
            ast::Expressao::DuploLiteral(lit) => {
                self.bytecode_instructions
                    .push(format!("LOAD_CONST_DOUBLE {}", lit));
            }
            ast::Expressao::Nulo => self
                .bytecode_instructions
                .push("LOAD_CONST_NULL".to_string()),
            ast::Expressao::Decimal(lit) => {
                let s = lit.trim_end_matches('m');
                self.bytecode_instructions
                    .push(format!("LOAD_CONST_DECIMAL {}", s))
            }
            ast::Expressao::Identificador(nome) => {
                // Se o identificador é um parâmetro/variável local do método/construtor, priorizar variável
                let is_local = self
                    .current_params
                    .as_ref()
                    .map(|ps| ps.contains(nome))
                    .unwrap_or(false);
                if let Some(class_name) = &self.current_class_name {
                    if let Some(class_info) = self.type_checker.classes.get(class_name) {
                        let mut current_class = Some(*class_info);
                        while let Some(class_decl) = current_class {
                            if class_decl.propriedades.iter().any(|p| p.nome == *nome)
                                || class_decl.campos.iter().any(|f| f.nome == *nome)
                            {
                                // Somente acessar como propriedade se NÃO houver variável local com o mesmo nome
                                if !is_local {
                                    self.bytecode_instructions
                                        .push(format!("LOAD_VAR {}", "este"));
                                    self.bytecode_instructions
                                        .push(format!("GET_PROPERTY {}", nome));
                                    return;
                                } else {
                                    break; // há variável local; cair para LOAD_VAR nome
                                }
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
                self.bytecode_instructions
                    .push(format!("LOAD_VAR {}", nome));
            }

            ast::Expressao::Este => {
                // empilha o objeto atual do método
                self.bytecode_instructions
                    .push(format!("LOAD_VAR {}", "este"));
            }

            ast::Expressao::AcessoMembro(obj_expr, membro) => {
                if let ast::Expressao::Identificador(class_name) = &**obj_expr {
                    let full_class_name = self
                        .type_checker
                        .resolver_nome_classe(class_name, &self.namespace_path);
                    // if self.type_checker.is_static_class(&full_class_name) {
                    if self.type_checker.is_static_class(&full_class_name) {
                        // Acesso a membro estático
                        self.bytecode_instructions.push(format!(
                            "GET_STATIC_PROPERTY {} {}",
                            full_class_name, membro
                        ));
                        return;
                    }
                    // Enumeração: emite o índice do membro como inteiro
                    let fqn_enum = self
                        .type_checker
                        .resolver_nome_enum(class_name, &self.namespace_path);
                    if let Some(en) = self.type_checker.enums.get(&fqn_enum) {
                        if let Some(idx) = en.valores.iter().position(|v| v == membro) {
                            self.bytecode_instructions
                                .push(format!("LOAD_CONST_INT {}", idx));
                            return;
                        }
                    }
                }

                // Acesso a membro de instância
                self.generate_expressao(obj_expr);
                if membro == "tamanho" {
                    self.bytecode_instructions.push("GET_LENGTH".to_string());
                } else {
                    self.bytecode_instructions
                        .push(format!("GET_PROPERTY {}", membro));
                }
            }

            // Expressão para criar um novo objeto ou delegado
            ast::Expressao::NovoObjeto(tipo, argumentos) => {
                let (norm_tipo, _) = self
                    .type_checker
                    .normalize_tipo_ro(tipo, &self.namespace_path);
                if let ast::Tipo::Delegado(_) = norm_tipo {
                    if let Some(arg0) = argumentos.first() {
                        self.generate_expressao_com_tipo(arg0, &norm_tipo);
                    } else {
                        self.bytecode_instructions
                            .push("LOAD_CONST_NULL".to_string());
                    }
                    return;
                }

                let classe_nome = match tipo {
                    ast::Tipo::Classe(n) => n.clone(),
                    ast::Tipo::Aplicado { nome, .. } => nome.clone(),
                    _ => panic!("Instanciação de tipo não suportado em bytecode: {:?}", tipo),
                };
                let nome_completo = self
                    .type_checker
                    .resolver_nome_classe(&classe_nome, &self.namespace_path);

                if let Some(class_decl) = self.get_class_declaration(&nome_completo) {
                    if class_decl.eh_abstrata {
                        panic!(
                            "Não é possível instanciar classe abstrata: {}",
                            nome_completo
                        );
                    }
                }

                let mut final_args_count = 0;
                if let Some(class_decl) = self.get_class_declaration(&nome_completo) {
                    if let Some(constructor) = class_decl.construtores.first() {
                        let mut arg_idx = 0;
                        for param in &constructor.parametros {
                            if let Some(arg_expr) = argumentos.get(arg_idx) {
                                self.generate_expressao_com_tipo(arg_expr, &param.tipo);
                                arg_idx += 1;
                            } else if let Some(default_val_expr) = &param.valor_padrao {
                                self.generate_expressao_com_tipo(default_val_expr, &param.tipo);
                            } else {
                                self.bytecode_instructions
                                    .push("LOAD_CONST_NULL".to_string());
                            }
                            final_args_count += 1;
                        }
                    } else {
                        for arg in argumentos {
                            self.generate_expressao(arg);
                            final_args_count += 1;
                        }
                    }
                } else {
                    for arg in argumentos {
                        self.generate_expressao(arg);
                        final_args_count += 1;
                    }
                }

                self.bytecode_instructions
                    .push(format!("NEW_OBJECT {} {}", nome_completo, final_args_count));
            }
            ast::Expressao::NovoArray(tipo, tamanho) => {
                self.generate_expressao(tamanho);
                // O operando de tipo vai sem espaços para não quebrar o
                // formato de uma instrução por linha do .pbc.
                let tipo_str = format!("{:?}", tipo).split_whitespace().collect::<String>();
                self.bytecode_instructions
                    .push(format!("NEW_ARRAY_OF_TYPE {}", tipo_str));
            }

            // Modificado: Operadores Aritméticos - Distinguir concatenação de soma numérica
            ast::Expressao::Aritmetica(op, esq, dir) => {
                self.generate_expressao(esq);
                self.generate_expressao(dir);
                match op {
                    ast::OperadorAritmetico::Soma => {
                        self.bytecode_instructions.push("ADD".to_string());
                    }
                    ast::OperadorAritmetico::Subtracao => {
                        self.bytecode_instructions.push("SUB".to_string())
                    }
                    ast::OperadorAritmetico::Multiplicacao => {
                        self.bytecode_instructions.push("MUL".to_string())
                    }
                    ast::OperadorAritmetico::Divisao => {
                        self.bytecode_instructions.push("DIV".to_string())
                    }
                    ast::OperadorAritmetico::Modulo => {
                        self.bytecode_instructions.push("MOD".to_string())
                    }
                }
            }

            ast::Expressao::ListaLiteral(itens) => {
                for e in itens {
                    self.generate_expressao(e);
                }
                self.bytecode_instructions
                    .push(format!("NEW_ARRAY {}", itens.len()));
            }

            ast::Expressao::AcessoIndice(obj, idx) => {
                self.generate_expressao(obj);
                self.generate_expressao(idx);
                self.bytecode_instructions.push("GET_INDEX".to_string());
            }

            // Adicionado: Operadores de Comparação
            ast::Expressao::Comparacao(op, esq, dir) => {
                self.generate_expressao(esq);
                self.generate_expressao(dir);
                match op {
                    ast::OperadorComparacao::Igual => {
                        self.bytecode_instructions.push("COMPARE_EQ".to_string())
                    }
                    ast::OperadorComparacao::Diferente => {
                        self.bytecode_instructions.push("COMPARE_NE".to_string())
                    }
                    ast::OperadorComparacao::Menor => {
                        self.bytecode_instructions.push("COMPARE_LT".to_string())
                    }
                    ast::OperadorComparacao::MaiorQue => {
                        self.bytecode_instructions.push("COMPARE_GT".to_string())
                    }
                    ast::OperadorComparacao::MenorIgual => {
                        self.bytecode_instructions.push("COMPARE_LE".to_string())
                    }
                    ast::OperadorComparacao::MaiorIgual => {
                        self.bytecode_instructions.push("COMPARE_GE".to_string())
                    }
                }
            }

            // Adicionado: Operadores Unários
            ast::Expressao::Unario(op, expr) => {
                self.generate_expressao(expr);
                match op {
                    ast::OperadorUnario::NegacaoLogica => {
                        self.bytecode_instructions.push("NEGATE_BOOL".to_string())
                    }
                    ast::OperadorUnario::NegacaoNumerica => {
                        self.bytecode_instructions.push("NEGATE_INT".to_string())
                    }
                }
            }

            ast::Expressao::StringInterpolada(partes) => {
                // Empilha cada pedaço (texto ou expressão)
                for parte in partes {
                    match parte {
                        ast::PartStringInterpolada::Texto(s) => {
                            let escaped = super::util::escapar_texto_bytecode(s);
                            self.bytecode_instructions
                                .push(format!("LOAD_CONST_STR \"{}\"", escaped));
                        }
                        ast::PartStringInterpolada::Expressao(e) => {
                            self.generate_expressao(e);
                        }
                    }
                }
                // Concatena tudo; resultado fica no topo da pilha
                self.bytecode_instructions
                    .push(format!("CONCAT {}", partes.len()));
            }

            ast::Expressao::Chamada(nome_funcao, argumentos) => {
                if let Some(var_t) = self.var_tipos.get(nome_funcao).cloned() {
                    if self.eh_tipo_delegado(&var_t) {
                        let param_tipos = self.assinatura_parametros_chamada(&var_t);
                        self.bytecode_instructions
                            .push(format!("LOAD_VAR {}", nome_funcao));
                        self.emit_args_com_assinatura(argumentos, param_tipos.as_deref());
                        self.bytecode_instructions
                            .push(format!("CALL_DELEGATE {}", argumentos.len()));
                        return;
                    }
                }
                if let Some(class_fqn) = self.current_class_name.clone() {
                    if let Some(MembroClasseInfo::CampoOuProp {
                        tipo,
                        eh_estatico,
                        owner_fqn,
                    }) = self.buscar_membro_em_hierarquia(&class_fqn, nome_funcao)
                    {
                        if self.eh_tipo_delegado(&tipo) {
                            let param_tipos = self.assinatura_parametros_chamada(&tipo);
                            if eh_estatico {
                                self.bytecode_instructions.push(format!(
                                    "GET_STATIC_PROPERTY {} {}",
                                    owner_fqn, nome_funcao
                                ));
                            } else {
                                self.bytecode_instructions
                                    .push("LOAD_VAR este".to_string());
                                self.bytecode_instructions
                                    .push(format!("GET_PROPERTY {}", nome_funcao));
                            }
                            self.emit_args_com_assinatura(argumentos, param_tipos.as_deref());
                            self.bytecode_instructions
                                .push(format!("CALL_DELEGATE {}", argumentos.len()));
                            return;
                        }
                    }
                }

                let nome_completo = self
                    .type_checker
                    .resolver_nome_funcao(nome_funcao, &self.namespace_path);
                let param_tipos: Option<Vec<ast::Tipo>> = self
                    .buscar_declaracao_funcao(&nome_completo)
                    .map(|f| f.parametros.iter().map(|p| p.tipo.clone()).collect());
                self.emit_args_com_assinatura(argumentos, param_tipos.as_deref());

                if nome_completo == "LerArquivoAssíncrono"
                    || nome_completo == "EscreverArquivoAssíncrono"
                {
                    self.bytecode_instructions.push(format!(
                        "CALL_STATIC_NATIVE_ASYNC {} {}",
                        nome_completo,
                        argumentos.len()
                    ));
                } else {
                    self.bytecode_instructions.push(format!(
                        "CALL_FUNCTION {} {}",
                        nome_completo,
                        argumentos.len()
                    ));
                }
            }

            ast::Expressao::ChamadaIndireta(callee_expr, argumentos) => {
                let callee_tipo = self.type_checker.get_expr_type(
                    callee_expr,
                    &self.namespace_path,
                    self.current_class_name.as_ref(),
                    &self.var_tipos,
                );
                let param_tipos = self.assinatura_parametros_chamada(&callee_tipo);
                self.generate_expressao(callee_expr);
                self.emit_args_com_assinatura(argumentos, param_tipos.as_deref());
                self.bytecode_instructions
                    .push(format!("CALL_DELEGATE {}", argumentos.len()));
            }

            ast::Expressao::Aguarde(expr) => {
                self.generate_expressao(expr);
                self.bytecode_instructions.push("AWAIT".to_string());
            }

            ast::Expressao::ChamadaMetodo(objeto_expr, nome_metodo, argumentos) => {
                self.generate_chamada_metodo(objeto_expr, nome_metodo, argumentos);
            }

            // Para outras expressões não implementadas, remova a linha de comentário e implemente se necessário
            _ => { /* Fazer nada ou adicionar tratamento para outras expressões */ }
        }
    }

    pub(crate) fn generate_chamada_metodo(
        &mut self,
        objeto_expr: &ast::Expressao,
        nome_metodo: &str,
        argumentos: &[ast::Expressao],
    ) {
        let obj_tipo = self.type_checker.get_expr_type(
            objeto_expr,
            &self.namespace_path,
            self.current_class_name.as_ref(),
            &self.var_tipos,
        );
        if self.eh_tipo_delegado(&obj_tipo) && nome_metodo == "Invocar" {
            let param_tipos = self.assinatura_parametros_chamada(&obj_tipo);
            self.generate_expressao(objeto_expr);
            self.emit_args_com_assinatura(argumentos, param_tipos.as_deref());
            self.bytecode_instructions
                .push(format!("CALL_DELEGATE {}", argumentos.len()));
            return;
        }

        if let ast::Expressao::Identificador(cls_name) = objeto_expr {
            let is_local = self.var_tipos.contains_key(cls_name)
                || self
                    .current_params
                    .as_ref()
                    .is_some_and(|p| p.contains(cls_name));
            if !is_local {
                let cls_fqn = self
                    .type_checker
                    .resolver_nome_classe(cls_name, &self.namespace_path);
                if let Some(MembroClasseInfo::CampoOuProp {
                    tipo,
                    eh_estatico: true,
                    owner_fqn,
                }) = self.buscar_membro_em_hierarquia(&cls_fqn, nome_metodo)
                {
                    if self.eh_tipo_delegado(&tipo) {
                        let param_tipos = self.assinatura_parametros_chamada(&tipo);
                        self.bytecode_instructions.push(format!(
                            "GET_STATIC_PROPERTY {} {}",
                            owner_fqn, nome_metodo
                        ));
                        self.emit_args_com_assinatura(argumentos, param_tipos.as_deref());
                        self.bytecode_instructions
                            .push(format!("CALL_DELEGATE {}", argumentos.len()));
                        return;
                    }
                }
            }
        }

        if let Some(prop_tipo) = self.resolver_tipo_membro(objeto_expr, nome_metodo) {
            if self.eh_tipo_delegado(&prop_tipo) {
                let param_tipos = self.assinatura_parametros_chamada(&prop_tipo);
                self.generate_expressao(objeto_expr);
                self.bytecode_instructions
                    .push(format!("GET_PROPERTY {}", nome_metodo));
                self.emit_args_com_assinatura(argumentos, param_tipos.as_deref());
                self.bytecode_instructions
                    .push(format!("CALL_DELEGATE {}", argumentos.len()));
                return;
            }
        }

        let mut is_static_call = false;
        let mut class_fqn_opt = None;

        if let ast::Expressao::Identificador(nome_classe) = objeto_expr {
                    let full_class_name = self
                        .type_checker
                        .resolver_nome_classe(nome_classe, &self.namespace_path);
                    if let Some(classe_info) =
                        self.type_checker.resolved_classes.get(&full_class_name)
                    {
                        if classe_info.eh_estatica {
                            is_static_call = true;
                            class_fqn_opt = Some(full_class_name);
                        }
                    } else {
                        // NOVO: Verificar se a classe está na biblioteca externa
                        if let Some(bib) = &self.type_checker.biblioteca_externa {
                            if let Some(LibSimbolo::Classe(lib_classe)) =
                                bib.simbolos.get(&full_class_name)
                            {
                                if lib_classe.eh_estatica {
                                    is_static_call = true;
                                    class_fqn_opt = Some(full_class_name);
                                }
                            }
                        }
                    }
                }

                if !is_static_call {
                    // Inferir tipo sem modificar o type_checker usando apenas as informações resolvidas
                    if let ast::Expressao::Identificador(nome_var) = objeto_expr {
                        // Tentar resolver como nome de classe
                        let full_class_name = self
                            .type_checker
                            .resolver_nome_classe(nome_var, &self.namespace_path);
                        if self
                            .type_checker
                            .resolved_classes
                            .contains_key(&full_class_name)
                        {
                            class_fqn_opt = Some(full_class_name);
                        } else {
                            // NOVO: Verificar se a classe está na biblioteca externa
                            if let Some(bib) = &self.type_checker.biblioteca_externa {
                                if bib.simbolos.contains_key(&full_class_name) {
                                    class_fqn_opt = Some(full_class_name);
                                }
                            }
                        }
                    }
                }

                // NOVO: Consultar biblioteca externa para métodos nativos
                let class_fqn = if let Some(fqn) = &class_fqn_opt {
                    fqn.clone()
                } else if let ast::Expressao::Identificador(nome_classe) = objeto_expr {
                    self.type_checker
                        .resolver_nome_classe(nome_classe, &self.namespace_path)
                } else {
                    String::new()
                };

                if !class_fqn.is_empty() {
                    if let Some(bib) = &self.type_checker.biblioteca_externa {
                        if let Some(LibSimbolo::Classe(lib_classe)) = bib.simbolos.get(&class_fqn) {
                            if let Some(lib_metodo) = lib_classe.metodos.get(nome_metodo) {
                                if let Some(chave_nativa) = lib_metodo
                                    .chave_nativa
                                    .as_deref()
                                    .filter(|c| ast::chave_nativa_valida(c))
                                {
                                    // É uma chamada nativa da biblioteca externa
                                    // O modificador estático é do método, não da classe
                                    let eh_estatica = lib_metodo.eh_estatica;
                                    let sufixo_async = if lib_metodo.eh_assincrona { "_ASYNC" } else { "" };
                                    if eh_estatica {
                                        for arg in argumentos {
                                            self.generate_expressao(arg);
                                        }
                                        self.bytecode_instructions.push(format!(
                                            "CALL_STATIC_NATIVE{} {} {}",
                                            sufixo_async,
                                            chave_nativa,
                                            argumentos.len()
                                        ));
                                    } else {
                                        self.generate_expressao(objeto_expr);
                                        for arg in argumentos {
                                            self.generate_expressao(arg);
                                        }
                                        self.bytecode_instructions.push(format!(
                                            "CALL_NATIVE{} {} {}",
                                            sufixo_async,
                                            chave_nativa,
                                            argumentos.len()
                                        ));
                                    }
                                    return;
                                }
                            }
                        }
                    }
                }

                if let Some(ref class_fqn) = class_fqn_opt {
                    if let Some(class_info) = self.type_checker.resolved_classes.get(class_fqn) {
                        if let Some(metodo_info) = class_info.methods.get(nome_metodo) {
                            if let Some(nativo_attr) =
                                metodo_info.attributes.iter().find(|a| a.name == "Nativo")
                            {
                                let chave_nativa = nativo_attr
                                    .arguments
                                    .get(0)
                                    .and_then(|e| match e {
                                        ast::Expressao::Texto(s)
                                            if ast::chave_nativa_valida(s) =>
                                        {
                                            Some(s.as_str())
                                        }
                                        _ => None,
                                    });
                                if let Some(chave_nativa) = chave_nativa {
                                    // É uma chamada nativa
                                    let sufixo_async = if metodo_info.eh_assincrona { "_ASYNC" } else { "" };
                                    if is_static_call || metodo_info.eh_estatica {
                                        for arg in argumentos {
                                            self.generate_expressao(arg);
                                        }
                                        self.bytecode_instructions.push(format!(
                                            "CALL_STATIC_NATIVE{} {} {}",
                                            sufixo_async,
                                            chave_nativa,
                                            argumentos.len()
                                        ));
                                    } else {
                                        self.generate_expressao(objeto_expr); // Empilha 'este'
                                        for arg in argumentos {
                                            self.generate_expressao(arg);
                                        }
                                        self.bytecode_instructions.push(format!(
                                            "CALL_NATIVE{} {} {}",
                                            sufixo_async,
                                            chave_nativa,
                                            argumentos.len()
                                        ));
                                    }
                                    return; // Fim do tratamento para chamada nativa
                                }
                            }
                        }
                    }
                }

                // Lógica original para chamadas não-nativas
                let target_class_fqn: Option<String> = class_fqn_opt.clone().or_else(|| {
                    let (norm_obj, _) = self
                        .type_checker
                        .normalize_tipo_ro(&obj_tipo, &self.namespace_path);
                    match norm_obj {
                        ast::Tipo::Classe(n) | ast::Tipo::Aplicado { nome: n, .. } => Some(
                            self.type_checker
                                .resolver_nome_classe(&n, &self.namespace_path),
                        ),
                        _ => None,
                    }
                });
                let method_param_tipos: Option<Vec<ast::Tipo>> = target_class_fqn.and_then(|fqn| {
                    let mut curr = Some(fqn);
                    let mut depth = 0;
                    while let Some(c_fqn) = curr {
                        depth += 1;
                        if depth > 64 {
                            break;
                        }
                        let c = self.type_checker.classes.get(&c_fqn).copied()?;
                        if let Some(m) = c.metodos.iter().find(|m| m.nome == nome_metodo) {
                            return Some(m.parametros.iter().map(|p| p.tipo.clone()).collect());
                        }
                        curr = c.classe_pai.as_ref().and_then(|p| match p {
                            ast::Tipo::Classe(n) | ast::Tipo::Aplicado { nome: n, .. } => Some(
                                self.type_checker
                                    .resolver_nome_classe(n, &self.namespace_path),
                            ),
                            _ => None,
                        });
                    }
                    None
                });

                if is_static_call {
                    if let ast::Expressao::Identificador(nome_classe) = objeto_expr {
                        let full_class_name = self
                            .type_checker
                            .resolver_nome_classe(nome_classe, &self.namespace_path);
                        self.emit_args_com_assinatura(argumentos, method_param_tipos.as_deref());
                        self.bytecode_instructions.push(format!(
                            "CALL_STATIC_METHOD {} {} {}",
                            full_class_name,
                            nome_metodo,
                            argumentos.len()
                        ));
                        return;
                    }
                }

                // Chamada de método de instância
                self.generate_expressao(objeto_expr);
                self.emit_args_com_assinatura(argumentos, method_param_tipos.as_deref());
                let instrucao = format!("CALL_METHOD {} {}", nome_metodo, argumentos.len());
                self.bytecode_instructions.push(instrucao);
    }
}
