use crate::ast;
use crate::ast::*;
use crate::error::{ErroCompilador, TipoErro};
use crate::library_loader::{self, LibSimbolo};
use std::collections::{HashMap, HashSet};
use super::{ResolvedClassInfo, string_para_tipo};
use super::VerificadorTipos;

impl<'a> VerificadorTipos<'a> {
    pub fn inferir_tipo_expressao(
        &mut self,
        expressao: &Expressao,
        namespace_atual: &str,
        classe_atual: Option<&String>,
        escopo_vars: &HashMap<String, Tipo>,
    ) -> Tipo {
        match expressao {
            Expressao::Inteiro(_) => Tipo::Inteiro,
            Expressao::Texto(_) => Tipo::Texto,
            Expressao::Booleano(_) => Tipo::Booleano,
            Expressao::FlutuanteLiteral(_) => Tipo::Flutuante,
            Expressao::DuploLiteral(_) => Tipo::Duplo,
            Expressao::Decimal(_) => Tipo::Decimal,
            Expressao::Nulo => Tipo::Classe("objeto".to_string()),
            Expressao::Aguarde(inner) => match inner.as_ref() {
                Expressao::Chamada(nome, argumentos) => {
                    for argumento in argumentos {
                        self.inferir_tipo_expressao(
                            argumento,
                            namespace_atual,
                            classe_atual,
                            escopo_vars,
                        );
                    }
                    match nome.as_str() {
                        "LerArquivoAssíncrono" => Tipo::Texto,
                        "EscreverArquivoAssíncrono" | "VerificarArquivoAssíncrono" => {
                            Tipo::Booleano
                        }
                        _ => {
                            let fqn = self.resolver_nome_funcao(nome, namespace_atual);
                            match self.simbolos_namespaces.get(&fqn) {
                                Some(Declaracao::DeclaracaoFuncao(function))
                                    if function.eh_assincrona =>
                                {
                                    function.tipo_retorno.clone().unwrap_or(Tipo::Vazio)
                                }
                                _ => {
                                    self.erros.push(ErroCompilador::novo(
                                        TipoErro::Semântico,
                                        format!(
                                        "aguarde requer uma função assíncrona; '{}' não foi encontrada ou não foi marcada como assíncrona.",
                                        nome
                                    )));
                                    Tipo::Inferido
                                }
                            }
                        }
                    }
                }
                Expressao::ChamadaMetodo(objeto, metodo, argumentos) => {
                    for argumento in argumentos {
                        self.inferir_tipo_expressao(
                            argumento,
                            namespace_atual,
                            classe_atual,
                            escopo_vars,
                        );
                    }
                    // Resolve a classe do objeto quando for um identificador simples
                    // (ex.: `Arquivo.LerTextoAssíncrono(...)`, `cliente.ObterAsync(...)`).
                    if let Expressao::Identificador(nome) = objeto.as_ref() {
                        let fqn = self.resolver_nome_classe(nome, namespace_atual);
                        // Método assíncrono em classe resolvida (código-fonte)
                        if let Some(class_info) = self.resolved_classes.get(&fqn) {
                            if let Some(m) = class_info.methods.get(metodo.as_str()) {
                                if m.eh_assincrona {
                                    return m.tipo_retorno.clone().unwrap_or(Tipo::Vazio);
                                }
                            }
                        }
                        // Método assíncrono em biblioteca externa (.pbl)
                        if let Some(bib) = &self.biblioteca_externa {
                            if let Some(LibSimbolo::Classe(lib_classe)) = bib.simbolos.get(&fqn)
                            {
                                if let Some(lib_metodo) = lib_classe.metodos.get(metodo.as_str()) {
                                    if lib_metodo.eh_assincrona {
                                        return string_para_tipo(&lib_metodo.tipo_retorno);
                                    }
                                }
                            }
                        }
                    }
                    // Método assíncrono sobre variável cujo tipo é uma classe
                    // da stdlib (ex.: `aguarde http.ObterAssincrono(...)`).
                    if let Expressao::Identificador(nome) = objeto.as_ref() {
                        if let Some(tipo_obj) = escopo_vars.get(nome) {
                            let nome_classe = match tipo_obj {
                                Tipo::Classe(n) => Some(n.clone()),
                                Tipo::Aplicado { nome: n, .. } => Some(n.clone()),
                                _ => None,
                            };
                            if let Some(n) = nome_classe {
                                let fqn = self.resolver_nome_classe(&n, namespace_atual);
                                for cand in [fqn, n] {
                                    if let Some(bib) = &self.biblioteca_externa {
                                        if let Some(LibSimbolo::Classe(lib_classe)) =
                                            bib.simbolos.get(&cand)
                                        {
                                            if let Some(lib_metodo) =
                                                lib_classe.metodos.get(metodo.as_str())
                                            {
                                                if lib_metodo.eh_assincrona {
                                                    return string_para_tipo(
                                                        &lib_metodo.tipo_retorno,
                                                    );
                                                }
                                            }
                                        }
                                    }
                                    if let Some(class_info) = self.resolved_classes.get(&cand) {
                                        if let Some(m) = class_info.methods.get(metodo.as_str()) {
                                            if m.eh_assincrona {
                                                return m
                                                    .tipo_retorno
                                                    .clone()
                                                    .unwrap_or(Tipo::Vazio);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // Compatibilidade legada: chamadas em `Arquivo` (nomes hardcoded)
                    if matches!(objeto.as_ref(), Expressao::Identificador(nome) if nome == "Arquivo") {
                        match metodo.as_str() {
                            "LerTextoAssíncrono" => Tipo::Texto,
                            "EscreverTextoAssíncrono" | "ExisteAssíncrono" => Tipo::Booleano,
                            _ => Tipo::Inferido,
                        }
                    } else {
                        self.erros.push(ErroCompilador::novo(
                            TipoErro::Semântico,
                            "aguarde requer uma chamada assíncrona.".to_string(),
                        ));
                        Tipo::Inferido
                    }
                }
                _ => {
                    self.erros.push(ErroCompilador::novo(
                        TipoErro::Semântico,
                        "aguarde requer uma chamada assíncrona.".to_string(),
                    ));
                    Tipo::Inferido
                }
            },
            Expressao::Este => {
                classe_atual.map_or(Tipo::Inferido, |nome| Tipo::Classe(nome.clone()))
            }
            Expressao::Identificador(nome) => {
                if escopo_vars.contains_key(nome) {
                    return escopo_vars.get(nome).unwrap().clone();
                }
                if let Some(class_name) = classe_atual {
                    if let Some(class_info) = self.resolved_classes.get(class_name) {
                        if class_info.properties.iter().any(|p| p.nome == *nome)
                            || class_info.fields.iter().any(|f| f.nome == *nome)
                        {
                            return self.inferir_tipo_expressao(
                                &Expressao::AcessoMembro(Box::new(Expressao::Este), nome.clone()),
                                namespace_atual,
                                classe_atual,
                                escopo_vars,
                            );
                        }
                    }
                }
                // Se o nome é um namespace stdlib (ex: "Sistema"), trata como classe para acesso a membros
                if self.eh_classe_stdlib(nome) {
                    return Tipo::Classe(nome.to_string());
                }
                // Classe?
                let fqn_class = self.resolver_nome_classe(nome, namespace_atual);
                if self.classes.contains_key(&fqn_class) {
                    return Tipo::Classe(fqn_class);
                }
                // NOVO: Verificar se a classe está na biblioteca externa
                if let Some(bib) = &self.biblioteca_externa {
                    if bib.simbolos.contains_key(&fqn_class) {
                        return Tipo::Classe(fqn_class);
                    }
                }
                // Se a classe está em um namespace stdlib, confia que existe (evita erro)
                let namespace_do_identificador = if fqn_class.contains('.') {
                    fqn_class.rfind('.').map(|i| &fqn_class[..i]).unwrap_or("")
                } else {
                    ""
                };
                if self.eh_classe_stdlib(&namespace_do_identificador) {
                    return Tipo::Classe(fqn_class);
                }
                // Enum?
                let fqn_enum = self.resolver_nome_enum(nome, namespace_atual);
                if self.enums.contains_key(&fqn_enum) {
                    return Tipo::Enum(fqn_enum);
                }
                self.erros.push(ErroCompilador::novo(
                    TipoErro::Semântico,
                    format!("Identificador \"{}\" não encontrado.", nome),
                ));
                Tipo::Inferido
            }
            Expressao::AcessoMembro(obj_expr, membro_nome) => {
                let obj_tipo = self.inferir_tipo_expressao(
                    obj_expr,
                    namespace_atual,
                    classe_atual,
                    escopo_vars,
                );

                let lookup_class_name = match &obj_tipo {
                    Tipo::Classe(nome) => Some(nome.clone()),
                    Tipo::Aplicado { nome, .. } => Some(nome.clone()),
                    _ => None,
                };

                if let Some(nome_classe) = lookup_class_name {
                    let fqn = self.resolver_nome_classe(&nome_classe, namespace_atual);

                    // NOVO: Consultar biblioteca externa para métodos
                    if let Some(bib) = &self.biblioteca_externa {
                        if let Some(LibSimbolo::Classe(lib_classe)) = bib.simbolos.get(&fqn) {
                            if let Some(metodo) = lib_classe.metodos.get(membro_nome) {
                                return string_para_tipo(&metodo.tipo_retorno);
                            }
                        }
                    }

                    if let Some(class_info) = self.resolved_classes.get(&fqn) {
                        if let Some(prop) = class_info
                            .properties
                            .iter()
                            .find(|p| p.nome == *membro_nome)
                        {
                            // Verificar modificador de acesso para propriedades (semântica C#)
                            let is_private = prop.modificador == ModificadorAcesso::Privado;
                            let is_protected = prop.modificador == ModificadorAcesso::Protegido;
                            let inside_same = classe_atual.map_or(false, |c| c == &fqn);
                            let inside_sub =
                                classe_atual.map_or(false, |c| self.is_subclass_of(c, &fqn));

                            if is_private && !inside_same {
                                self.erros.push(ErroCompilador::novo(
                                    TipoErro::Semântico,
                                    format!(
                                    "A propriedade '{}' de '{}' é inacessível: é privada e só pode ser acessada dentro da própria classe.",
                                    membro_nome, fqn
                                )));
                            } else if is_protected && !inside_same && !inside_sub {
                                self.erros.push(ErroCompilador::novo(
                                    TipoErro::Semântico,
                                    format!(
                                    "A propriedade '{}' de '{}' é inacessível: é protegida e só pode ser acessada dentro da classe ou de subclasses.",
                                    membro_nome, fqn
                                )));
                            }
                            return self.normalize_tipo_ro(&prop.tipo, &self.get_namespace_from_full_name(&fqn)).0;
                        }
                        if let Some(field) =
                            class_info.fields.iter().find(|f| f.nome == *membro_nome)
                        {
                            // Verificar modificador de acesso para campos (semântica C#)
                            let is_private = field.modificador == ModificadorAcesso::Privado;
                            let is_protected = field.modificador == ModificadorAcesso::Protegido;
                            let inside_same = classe_atual.map_or(false, |c| c == &fqn);
                            let inside_sub =
                                classe_atual.map_or(false, |c| self.is_subclass_of(c, &fqn));

                            if is_private && !inside_same {
                                self.erros.push(ErroCompilador::novo(
                                    TipoErro::Semântico,
                                    format!(
                                    "O campo '{}' de '{}' é inacessível: é privado e só pode ser acessado dentro da própria classe.",
                                    membro_nome, fqn
                                )));
                            } else if is_protected && !inside_same && !inside_sub {
                                self.erros.push(ErroCompilador::novo(
                                    TipoErro::Semântico,
                                    format!(
                                    "O campo '{}' de '{}' é inacessível: é protegido e só pode ser acessado dentro da classe ou de subclasses.",
                                    membro_nome, fqn
                                )));
                            }
                            return self.normalize_tipo_ro(&field.tipo, &self.get_namespace_from_full_name(&fqn)).0;
                        }
                    }
                }
                // Propriedade especial de arrays e textos
                if membro_nome == "tamanho" {
                    if matches!(obj_tipo, Tipo::Lista(_) | Tipo::Texto) {
                        return Tipo::Inteiro;
                    }
                }
                // Enum membro? O membro possui o tipo do próprio enum
                if let Tipo::Enum(ref fqn_enum) = obj_tipo {
                    if let Some(en) = self.enums.get(fqn_enum) {
                        if en.valores.iter().any(|v| v == membro_nome) {
                            return Tipo::Enum(fqn_enum.clone());
                        } else {
                            self.erros.push(ErroCompilador::novo(
                                TipoErro::Semântico,
                                format!(
                                    "Membro \"{}\" não existe no enum \"{}\".",
                                    membro_nome, fqn_enum
                                ),
                            ));
                        }
                    } else {
                        self.erros.push(ErroCompilador::novo(
                            TipoErro::Semântico,
                            format!(
                                "Enum \"{}\" não encontrado ao acessar membro \"{}\".",
                                fqn_enum, membro_nome
                            ),
                        ));
                    }
                }

                // Fallback: if the object is a class, we return Inferido but avoid immediate error
                if let Tipo::Classe(_) = obj_tipo {
                    return Tipo::Inferido;
                }

                Tipo::Inferido
            }
            Expressao::ListaLiteral(items) => {
                // Inferência de tipo para listas: tenta encontrar tipo comum
                if items.is_empty() {
                    return Tipo::Lista(Box::new(Tipo::Inferido));
                }
                // Coletar tipos de todos os itens
                let tipos: Vec<Tipo> = items
                    .iter()
                    .map(|e| {
                        self.inferir_tipo_expressao(e, namespace_atual, classe_atual, escopo_vars)
                    })
                    .collect();
                // 1) Se todos compatíveis com o primeiro (e vice-versa), use o primeiro
                let first = tipos[0].clone();
                let mut todos_compat = true;
                for t in &tipos[1..] {
                    if !self.tipos_compativeis_atribuicao(&first, t)
                        || !self.tipos_compativeis_atribuicao(t, &first)
                    {
                        todos_compat = false;
                        break;
                    }
                }
                if todos_compat {
                    return Tipo::Lista(Box::new(first));
                }
                // 2) Se todos forem classes, tentar achar interface comum

                let classes: Option<Vec<String>> = tipos
                    .iter()
                    .map(|t| {
                        if let Tipo::Classe(c) = t {
                            Some(c.clone())
                        } else {
                            None
                        }
                    })
                    .collect();
                if let Some(cls_vec) = classes {
                    if !cls_vec.is_empty() {
                        use std::collections::HashSet;
                        // Começa com interfaces do primeiro e intersecta com os demais
                        let mut intersec: HashSet<String> =
                            self.get_all_interfaces_of_class(&cls_vec[0]);
                        for c in &cls_vec[1..] {
                            let si = self.get_all_interfaces_of_class(c);
                            intersec = intersec.intersection(&si).cloned().collect::<HashSet<_>>();
                            if intersec.is_empty() {
                                break;
                            }
                        }
                        if let Some(iface_fqn) = intersec.into_iter().next() {
                            return Tipo::Lista(Box::new(Tipo::Classe(iface_fqn)));
                        }
                    }
                }
                // 3) Falha — tipos heterogêneos sem supertipo comum
                self.erros.push(ErroCompilador::novo(
                    TipoErro::Semântico,
                    "Elementos do array devem ter tipos compatíveis".into(),
                ));
                Tipo::Lista(Box::new(Tipo::Inferido))
            }
            Expressao::AcessoIndice(obj, idx) => {
                let t_obj =
                    self.inferir_tipo_expressao(obj, namespace_atual, classe_atual, escopo_vars);
                let t_idx =
                    self.inferir_tipo_expressao(idx, namespace_atual, classe_atual, escopo_vars);
                if t_idx != Tipo::Inteiro {
                    self.erros.push(ErroCompilador::novo(
                        TipoErro::Semântico,
                        "Índice de acesso deve ser inteiro".into(),
                    ));
                }
                if let Tipo::Lista(elem) = t_obj {
                    return *elem;
                }
                self.erros.push(ErroCompilador::novo(
                    TipoErro::Semântico,
                    "Acesso por índice requer lista".into(),
                ));
                Tipo::Inferido
            }
            Expressao::NovoObjeto(t, args) => {
                let (t_norm, mut errs) = self.normalize_tipo_ro(t, namespace_atual);
                self.erros.append(&mut errs);

                if let Tipo::Delegado(nome_del) = &t_norm {
                    if args.len() != 1 {
                        for arg in args {
                            self.inferir_tipo_expressao(arg, namespace_atual, classe_atual, escopo_vars);
                        }
                        self.erros.push(ErroCompilador::novo(
                            TipoErro::Semântico,
                            format!(
                                "O construtor do delegado '{}' exige exatamente 1 argumento (função ou método); recebidos {}.",
                                nome_del,
                                args.len()
                            ),
                        ));
                    } else {
                        let t_arg = self.verificar_expressao_com_tipo_esperado(
                            &args[0],
                            &t_norm,
                            namespace_atual,
                            classe_atual,
                            escopo_vars,
                        );
                        if t_arg != Tipo::Inferido
                            && !self.tipos_compativeis_atribuicao(&t_norm, &t_arg)
                        {
                            self.erros.push(ErroCompilador::novo(
                                TipoErro::Semântico,
                                format!(
                                    "Alvo incompatível para o delegado '{}': recebido {}.",
                                    nome_del, t_arg
                                ),
                            ));
                        }
                    }
                    return t_norm;
                }

                if let Tipo::Classe(nome_classe) = &t_norm {
                    if let Some(classe_decl) = self.classes.get(nome_classe).copied() {
                        if classe_decl.eh_abstrata {
                            self.erros.push(ErroCompilador::novo(
                                TipoErro::Semântico,
                                format!(
                                    "Não é possível instanciar a classe abstrata '{}'.",
                                    nome_classe
                                ),
                            ));
                        }
                        // Se não houver construtores definidos e a chamada é sem argumentos,
                        // é uma chamada ao construtor padrão implícito, que é público.
                        if classe_decl.construtores.is_empty() && args.is_empty() {
                            // Construtor padrão, acesso permitido.
                        } else if let Some(construtor) = classe_decl.construtores.iter().find(|c| {
                            // Aceita se o número de args está entre
                            // os parâmetros obrigatórios e o total (C# semantics)
                            let total = c.parametros.len();
                            let obrigatorios = c
                                .parametros
                                .iter()
                                .filter(|p| p.valor_padrao.is_none())
                                .count();
                            args.len() >= obrigatorios && args.len() <= total
                        }) {
                            let is_private = construtor.modificador == ModificadorAcesso::Privado;
                            let is_protected =
                                construtor.modificador == ModificadorAcesso::Protegido;

                            let is_inside_same_class = classe_atual
                                .map_or(false, |current_class_fqn| {
                                    current_class_fqn == nome_classe
                                });

                            let is_inside_subclass = if let Some(current_class_fqn) = classe_atual {
                                self.is_subclass_of(current_class_fqn, nome_classe)
                            } else {
                                false
                            };

                            if (is_private && !is_inside_same_class)
                                || (is_protected && !is_inside_subclass)
                            {
                                self.erros.push(ErroCompilador::novo(
                                    TipoErro::Semântico,
                                    format!(
                                    "O construtor da classe '{}' é inacessível devido ao seu nível de proteção.",
                                    nome_classe
                                )));
                            }

                            let ns_cls = self.get_namespace_from_full_name(nome_classe);
                            let param_tipos: Vec<Tipo> = construtor
                                .parametros
                                .iter()
                                .map(|p| self.normalize_tipo_ro(&p.tipo, &ns_cls).0)
                                .collect();
                            for (arg, p_tipo) in args.iter().zip(param_tipos.iter()) {
                                let t_arg = self.verificar_expressao_com_tipo_esperado(
                                    arg,
                                    p_tipo,
                                    namespace_atual,
                                    classe_atual,
                                    escopo_vars,
                                );
                                if t_arg != Tipo::Inferido
                                    && !self.tipos_compativeis_atribuicao(p_tipo, &t_arg)
                                {
                                    self.erros.push(ErroCompilador::novo(
                                        TipoErro::Semântico,
                                        format!(
                                            "Argumento incompatível no construtor de '{}': esperado {}, recebido {}.",
                                            nome_classe, p_tipo, t_arg
                                        ),
                                    ));
                                }
                            }
                        } else {
                            self.erros.push(ErroCompilador::novo(
                                TipoErro::Semântico,
                                format!(
                                "A classe '{}' não contém um construtor que receba {} argumentos.",
                                nome_classe,
                                args.len()
                            ),
                            ));
                        }
                    }
                }

                t_norm
            }
            Expressao::NovoArray(t, _) => {
                let (t_norm, mut errs) = self.normalize_tipo_ro(t, namespace_atual);
                self.erros.append(&mut errs);
                Tipo::Lista(Box::new(t_norm))
            }
            Expressao::Aritmetica(_, esq, dir) => {
                let te =
                    self.inferir_tipo_expressao(esq, namespace_atual, classe_atual, escopo_vars);
                let td =
                    self.inferir_tipo_expressao(dir, namespace_atual, classe_atual, escopo_vars);
                // Promoção numérica simples: Duplo > Flutuante > Inteiro; Decimal tratado a parte
                use Tipo::*;
                match (te, td) {
                    (Decimal, _) | (_, Decimal) => Decimal,
                    (Duplo, _) | (_, Duplo) => Duplo,
                    (Flutuante, _) | (_, Flutuante) => Flutuante,
                    (Inteiro, Inteiro) => Inteiro,
                    _ => Inteiro,
                }
            }
            Expressao::Comparacao(_, _, _) => Tipo::Booleano,
            Expressao::Logica(_, _, _) => Tipo::Booleano,
            Expressao::Chamada(nome, args) => {
                // 1) Variável local ou parâmetro (ex.: chamada de delegado `d(10)`)
                let var_ou_membro = escopo_vars.get(nome).cloned().or_else(|| {
                    classe_atual.and_then(|c| {
                        let ns_c = self.get_namespace_from_full_name(c);
                        self.resolved_classes.get(c).and_then(|ci| {
                            ci.properties
                                .iter()
                                .find(|p| p.nome == *nome)
                                .map(|p| self.normalize_tipo_ro(&p.tipo, &ns_c).0)
                                .or_else(|| {
                                    ci.fields
                                        .iter()
                                        .find(|f| f.nome == *nome)
                                        .map(|f| self.normalize_tipo_ro(&f.tipo, &ns_c).0)
                                })
                        })
                    })
                });

                if let Some(tipo_var) = var_ou_membro {
                    match tipo_var {
                        Tipo::Delegado(fqn_del) => {
                            if let Some((params_del, ret_del)) = self.assinatura_delegado(&fqn_del) {
                                self.validar_argumentos_chamada(
                                    nome,
                                    &params_del,
                                    args,
                                    namespace_atual,
                                    classe_atual,
                                    escopo_vars,
                                );
                                return ret_del;
                            }
                            return Tipo::Inferido;
                        }
                        Tipo::Funcao(params_fn, ret_fn) => {
                            self.validar_argumentos_chamada(
                                nome,
                                &params_fn,
                                args,
                                namespace_atual,
                                classe_atual,
                                escopo_vars,
                            );
                            return *ret_fn;
                        }
                        Tipo::Inferido => {
                            for arg in args {
                                self.inferir_tipo_expressao(arg, namespace_atual, classe_atual, escopo_vars);
                            }
                            return Tipo::Inferido;
                        }
                        outro => {
                            for arg in args {
                                self.inferir_tipo_expressao(arg, namespace_atual, classe_atual, escopo_vars);
                            }
                            self.erros.push(ErroCompilador::novo(
                                TipoErro::Semântico,
                                format!(
                                    "'{}' possui tipo {} e não pode ser chamado como função ou delegado.",
                                    nome, outro
                                ),
                            ));
                            return Tipo::Inferido;
                        }
                    }
                }

                // 2) Método da própria classe sendo chamado sem `este.`
                if let Some(c_fqn) = classe_atual {
                    if let Some(metodo) = self
                        .resolved_classes
                        .get(c_fqn)
                        .and_then(|ci| ci.methods.get(nome).copied())
                    {
                        let ns_c = self.get_namespace_from_full_name(c_fqn);
                        let param_tipos: Vec<Tipo> = metodo
                            .parametros
                            .iter()
                            .map(|p| self.normalize_tipo_ro(&p.tipo, &ns_c).0)
                            .collect();
                        let min_args = metodo
                            .parametros
                            .iter()
                            .filter(|p| p.valor_padrao.is_none())
                            .count();
                        self.validar_chamada_com_opcionais(
                            nome,
                            &param_tipos,
                            min_args,
                            args,
                            namespace_atual,
                            classe_atual,
                            escopo_vars,
                        );
                        return metodo
                            .tipo_retorno
                            .as_ref()
                            .map(|r| self.normalize_tipo_ro(r, &ns_c).0)
                            .unwrap_or(Tipo::Vazio);
                    }
                }

                // 3) Função livre no namespace / global
                let fqn_fn = self.resolver_nome_funcao(nome, namespace_atual);
                if let Some(Declaracao::DeclaracaoFuncao(func)) =
                    self.simbolos_namespaces.get(&fqn_fn).copied()
                {
                    let ns_f = self.get_namespace_from_full_name(&fqn_fn);
                    let param_tipos: Vec<Tipo> = func
                        .parametros
                        .iter()
                        .map(|p| self.normalize_tipo_ro(&p.tipo, &ns_f).0)
                        .collect();
                    let min_args = func
                        .parametros
                        .iter()
                        .filter(|p| p.valor_padrao.is_none())
                        .count();
                    self.validar_chamada_com_opcionais(
                        nome,
                        &param_tipos,
                        min_args,
                        args,
                        namespace_atual,
                        classe_atual,
                        escopo_vars,
                    );
                    return func
                        .tipo_retorno
                        .as_ref()
                        .map(|r| self.normalize_tipo_ro(r, &ns_f).0)
                        .unwrap_or(Tipo::Vazio);
                }

                for arg in args {
                    self.inferir_tipo_expressao(arg, namespace_atual, classe_atual, escopo_vars);
                }
                if nome == "tamanho" {
                    Tipo::Inteiro
                } else {
                    Tipo::Inferido
                }
            }
            Expressao::ChamadaIndireta(alvo_expr, args) => {
                let alvo_tipo = self.inferir_tipo_expressao(
                    alvo_expr,
                    namespace_atual,
                    classe_atual,
                    escopo_vars,
                );
                match alvo_tipo {
                    Tipo::Delegado(fqn_del) => {
                        if let Some((params_del, ret_del)) = self.assinatura_delegado(&fqn_del) {
                            self.validar_argumentos_chamada(
                                &fqn_del,
                                &params_del,
                                args,
                                namespace_atual,
                                classe_atual,
                                escopo_vars,
                            );
                            return ret_del;
                        }
                        Tipo::Inferido
                    }
                    Tipo::Funcao(params_fn, ret_fn) => {
                        self.validar_argumentos_chamada(
                            "função",
                            &params_fn,
                            args,
                            namespace_atual,
                            classe_atual,
                            escopo_vars,
                        );
                        *ret_fn
                    }
                    Tipo::Inferido => {
                        for arg in args {
                            self.inferir_tipo_expressao(arg, namespace_atual, classe_atual, escopo_vars);
                        }
                        Tipo::Inferido
                    }
                    outro => {
                        for arg in args {
                            self.inferir_tipo_expressao(arg, namespace_atual, classe_atual, escopo_vars);
                        }
                        self.erros.push(ErroCompilador::novo(
                            TipoErro::Semântico,
                            format!(
                                "Expressão do tipo {} não é chamável (esperado delegado ou função).",
                                outro
                            ),
                        ));
                        Tipo::Inferido
                    }
                }
            }
            Expressao::ChamadaMetodo(obj_expr, metodo_nome, args) => {
                let obj_tipo = self.inferir_tipo_expressao(
                    obj_expr,
                    namespace_atual,
                    classe_atual,
                    escopo_vars,
                );
                if let Tipo::Delegado(fqn_del) = &obj_tipo {
                    if metodo_nome == "Invocar" {
                        if let Some((params_del, ret_del)) = self.assinatura_delegado(fqn_del) {
                            self.validar_argumentos_chamada(
                                &format!("{}.Invocar", fqn_del),
                                &params_del,
                                args,
                                namespace_atual,
                                classe_atual,
                                escopo_vars,
                            );
                            return ret_del;
                        }
                        return Tipo::Inferido;
                    }
                    for arg in args {
                        self.inferir_tipo_expressao(arg, namespace_atual, classe_atual, escopo_vars);
                    }
                    self.erros.push(ErroCompilador::novo(
                        TipoErro::Semântico,
                        format!(
                            "Tipo delegado '{}' não possui método '{}'. Use invocação direta ou '.Invocar(...)'.",
                            fqn_del, metodo_nome
                        ),
                    ));
                    return Tipo::Inferido;
                }
                if let Tipo::Funcao(params_fn, ret_fn) = &obj_tipo {
                    if metodo_nome == "Invocar" {
                        self.validar_argumentos_chamada(
                            "Invocar",
                            params_fn,
                            args,
                            namespace_atual,
                            classe_atual,
                            escopo_vars,
                        );
                        return (**ret_fn).clone();
                    }
                }
                if let Tipo::Classe(nome_classe) = obj_tipo {
                    // NOVO: Consultar biblioteca externa primeiro
                    let lib_ret_tipo = self
                        .biblioteca_externa
                        .as_ref()
                        .and_then(|bib| bib.simbolos.get(&nome_classe))
                        .and_then(|s| match s {
                            LibSimbolo::Classe(lib_classe) => lib_classe.metodos.get(metodo_nome),
                            _ => None,
                        })
                        .map(|m| string_para_tipo(&m.tipo_retorno));
                    if let Some(ret_tipo) = lib_ret_tipo {
                        for arg in args {
                            self.inferir_tipo_expressao(arg, namespace_atual, classe_atual, escopo_vars);
                        }
                        return ret_tipo;
                    }
                    if let Some(class_info) = self.resolved_classes.get(&nome_classe).cloned() {
                        // Campo ou propriedade do tipo delegado chamado via `obj.campo(args)`
                        let ns_cls = self.get_namespace_from_full_name(&nome_classe);
                        let membro_delegado = class_info
                            .properties
                            .iter()
                            .find(|p| p.nome == *metodo_nome)
                            .map(|p| (p.modificador.clone(), self.normalize_tipo_ro(&p.tipo, &ns_cls).0))
                            .or_else(|| {
                                class_info
                                    .fields
                                    .iter()
                                    .find(|f| f.nome == *metodo_nome)
                                    .map(|f| (f.modificador.clone(), self.normalize_tipo_ro(&f.tipo, &ns_cls).0))
                            });

                        if let Some((modif, tipo_membro)) = membro_delegado {
                            if let Tipo::Delegado(fqn_del) = tipo_membro {
                                let is_private = modif == ModificadorAcesso::Privado;
                                let is_protected = modif == ModificadorAcesso::Protegido;
                                let inside_same = classe_atual.map_or(false, |c| c == &nome_classe);
                                let inside_sub = classe_atual
                                    .map_or(false, |c| self.is_subclass_of(c, &nome_classe));
                                if (is_private && !inside_same)
                                    || (is_protected && !inside_same && !inside_sub)
                                {
                                    self.erros.push(ErroCompilador::novo(
                                        TipoErro::Semântico,
                                        format!(
                                            "O membro '{}' de '{}' é inacessível devido ao seu nível de proteção.",
                                            metodo_nome, nome_classe
                                        ),
                                    ));
                                }
                                if let Some((params_del, ret_del)) = self.assinatura_delegado(&fqn_del) {
                                    self.validar_argumentos_chamada(
                                        metodo_nome,
                                        &params_del,
                                        args,
                                        namespace_atual,
                                        classe_atual,
                                        escopo_vars,
                                    );
                                    return ret_del;
                                }
                                return Tipo::Inferido;
                            }
                        }

                        if let Some(metodo) = class_info.methods.get(metodo_nome).copied() {
                            let mut is_static_access = false;
                            if let Expressao::Identificador(nome_id) = obj_expr.as_ref() {
                                if !escopo_vars.contains_key(nome_id) {
                                    let is_member = classe_atual
                                        .and_then(|c| self.resolved_classes.get(c))
                                        .map_or(false, |info| {
                                            info.properties.iter().any(|p| p.nome == *nome_id)
                                                || info.fields.iter().any(|f| f.nome == *nome_id)
                                        });
                                    if !is_member {
                                        is_static_access = true;
                                    }
                                }
                            }

                            if metodo.eh_estatica && !is_static_access {
                                self.erros.push(ErroCompilador::novo(
                                    TipoErro::Semântico,
                                    format!(
                                        "O método '{}' de '{}' é estático e não pode ser chamado a partir de uma instância.",
                                        metodo_nome, nome_classe
                                    )
                                ));
                            } else if !metodo.eh_estatica && is_static_access {
                                self.erros.push(ErroCompilador::novo(
                                    TipoErro::Semântico,
                                    format!(
                                        "O método '{}' de '{}' não é estático e não pode ser chamado diretamente pela classe.",
                                        metodo_nome, nome_classe
                                    )
                                ));
                            }

                            // Verificar modificador de acesso (semântica C#)
                            let is_private = metodo.modificador == ModificadorAcesso::Privado;
                            let is_protected = metodo.modificador == ModificadorAcesso::Protegido;
                            let inside_same = classe_atual.map_or(false, |c| c == &nome_classe);
                            let inside_sub = classe_atual
                                .map_or(false, |c| self.is_subclass_of(c, &nome_classe));

                            if is_private && !inside_same {
                                self.erros.push(ErroCompilador::novo(
                                    TipoErro::Semântico,
                                    format!(
                                        "O método '{}' de '{}' é inacessível: é privado e só pode ser chamado dentro da própria classe.",
                                        metodo_nome, nome_classe
                                    )
                                ));
                            } else if is_protected && !inside_same && !inside_sub {
                                self.erros.push(ErroCompilador::novo(
                                    TipoErro::Semântico,
                                    format!(
                                        "O método '{}' de '{}' é inacessível: é protegido e só pode ser chamado dentro da classe ou de subclasses.",
                                        metodo_nome, nome_classe
                                    )
                                ));
                            }

                            let param_tipos: Vec<Tipo> = metodo
                                .parametros
                                .iter()
                                .map(|p| self.normalize_tipo_ro(&p.tipo, &ns_cls).0)
                                .collect();
                            let min_args = metodo
                                .parametros
                                .iter()
                                .filter(|p| p.valor_padrao.is_none())
                                .count();
                            self.validar_chamada_com_opcionais(
                                metodo_nome,
                                &param_tipos,
                                min_args,
                                args,
                                namespace_atual,
                                classe_atual,
                                escopo_vars,
                            );
                            return metodo
                                .tipo_retorno
                                .as_ref()
                                .map(|r| self.normalize_tipo_ro(r, &ns_cls).0)
                                .unwrap_or(Tipo::Vazio);
                        }
                    }
                }
                for arg in args {
                    self.inferir_tipo_expressao(arg, namespace_atual, classe_atual, escopo_vars);
                }
                Tipo::Inferido
            }
            _ => Tipo::Inferido,
        }
    }

    pub fn get_expr_type(
        &self,
        expressao: &Expressao,
        namespace_atual: &str,
        classe_atual: Option<&String>,
        escopo_vars: &HashMap<String, Tipo>,
    ) -> Tipo {
        match expressao {
            Expressao::Inteiro(_) => Tipo::Inteiro,
            Expressao::Texto(_) => Tipo::Texto,
            Expressao::Booleano(_) => Tipo::Booleano,
            Expressao::Decimal(_) => Tipo::Decimal,
            Expressao::Nulo => Tipo::Classe("objeto".to_string()),
            Expressao::Este => {
                classe_atual.map_or(Tipo::Inferido, |nome| Tipo::Classe(nome.clone()))
            }
            Expressao::Identificador(nome) => {
                if escopo_vars.contains_key(nome) {
                    return escopo_vars.get(nome).unwrap().clone();
                }
                if let Some(class_name) = classe_atual {
                    if let Some(class_info) = self.resolved_classes.get(class_name) {
                        if class_info.properties.iter().any(|p| p.nome == *nome)
                            || class_info.fields.iter().any(|f| f.nome == *nome)
                        {
                            return self.get_expr_type(
                                &Expressao::AcessoMembro(Box::new(Expressao::Este), nome.clone()),
                                namespace_atual,
                                classe_atual,
                                escopo_vars,
                            );
                        }
                    }
                }
                let fqn_class = self.resolver_nome_classe(nome, namespace_atual);
                if self.classes.contains_key(&fqn_class) {
                    return Tipo::Classe(fqn_class);
                }
                // NOVO: Verificar se a classe está na biblioteca externa
                if let Some(bib) = &self.biblioteca_externa {
                    if bib.simbolos.contains_key(&fqn_class) {
                        return Tipo::Classe(fqn_class);
                    }
                }
                let fqn_enum = self.resolver_nome_enum(nome, namespace_atual);
                if self.enums.contains_key(&fqn_enum) {
                    return Tipo::Enum(fqn_enum);
                }
                Tipo::Inferido
            }
            Expressao::AcessoMembro(obj_expr, membro_nome) => {
                let obj_tipo =
                    self.get_expr_type(obj_expr, namespace_atual, classe_atual, escopo_vars);
                if let Tipo::Classe(ref nome_classe) = obj_tipo {
                    // NOVO: Consultar biblioteca externa primeiro
                    if let Some(bib) = &self.biblioteca_externa {
                        if let Some(LibSimbolo::Classe(lib_classe)) = bib.simbolos.get(nome_classe)
                        {
                            if let Some(metodo) = lib_classe.metodos.get(membro_nome) {
                                return string_para_tipo(&metodo.tipo_retorno);
                            }
                        }
                    }
                    if let Some(class_info) = self.resolved_classes.get(nome_classe) {
                        let ns_cls = self.get_namespace_from_full_name(nome_classe);
                        if let Some(prop) = class_info
                            .properties
                            .iter()
                            .find(|p| p.nome == *membro_nome)
                        {
                            return self.normalize_tipo_ro(&prop.tipo, &ns_cls).0;
                        }
                        if let Some(field) =
                            class_info.fields.iter().find(|f| f.nome == *membro_nome)
                        {
                            return self.normalize_tipo_ro(&field.tipo, &ns_cls).0;
                        }
                    }
                }
                if membro_nome == "tamanho" {
                    if matches!(obj_tipo, Tipo::Lista(_) | Tipo::Texto) {
                        return Tipo::Inteiro;
                    }
                }
                if let Tipo::Enum(ref fqn_enum) = obj_tipo {
                    if let Some(en) = self.enums.get(fqn_enum) {
                        if en.valores.iter().any(|v| v == membro_nome) {
                            return Tipo::Enum(fqn_enum.clone());
                        }
                    }
                }
                Tipo::Inferido
            }
            Expressao::ListaLiteral(items) => {
                if items.is_empty() {
                    return Tipo::Lista(Box::new(Tipo::Inferido));
                }
                let first =
                    self.get_expr_type(&items[0], namespace_atual, classe_atual, escopo_vars);
                return Tipo::Lista(Box::new(first));
            }
            Expressao::AcessoIndice(obj, _idx) => {
                let t_obj = self.get_expr_type(obj, namespace_atual, classe_atual, escopo_vars);
                if let Tipo::Lista(elem) = t_obj {
                    return *elem;
                }
                Tipo::Inferido
            }
            Expressao::NovoObjeto(t, _) => {
                let (t_norm, _) = self.normalize_tipo_ro(t, namespace_atual);
                t_norm
            }
            Expressao::NovoArray(t, _) => {
                let (t_norm, _) = self.normalize_tipo_ro(t, namespace_atual);
                Tipo::Lista(Box::new(t_norm))
            }
            Expressao::Aritmetica(_, esq, dir) => {
                let te = self.get_expr_type(esq, namespace_atual, classe_atual, escopo_vars);
                let td = self.get_expr_type(dir, namespace_atual, classe_atual, escopo_vars);
                use Tipo::*;
                match (te, td) {
                    (Decimal, _) | (_, Decimal) => Decimal,
                    (Duplo, _) | (_, Duplo) => Duplo,
                    (Flutuante, _) | (_, Flutuante) => Flutuante,
                    (Inteiro, Inteiro) => Inteiro,
                    _ => Inteiro,
                }
            }
            Expressao::Comparacao(_, _, _) => Tipo::Booleano,
            Expressao::Logica(_, _, _) => Tipo::Booleano,
            Expressao::Chamada(nome, _) => {
                if let Some(t) = escopo_vars.get(nome) {
                    match t {
                        Tipo::Delegado(fqn) => {
                            if let Some((_, ret)) = self.assinatura_delegado(fqn) {
                                return ret;
                            }
                        }
                        Tipo::Funcao(_, ret) => return (**ret).clone(),
                        _ => {}
                    }
                }
                let fqn_fn = self.resolver_nome_funcao(nome, namespace_atual);
                if let Some(Declaracao::DeclaracaoFuncao(func)) =
                    self.simbolos_namespaces.get(&fqn_fn)
                {
                    let ns_f = self.get_namespace_from_full_name(&fqn_fn);
                    return func
                        .tipo_retorno
                        .as_ref()
                        .map(|r| self.normalize_tipo_ro(r, &ns_f).0)
                        .unwrap_or(Tipo::Vazio);
                }
                Tipo::Inferido
            }
            Expressao::ChamadaIndireta(alvo, _) => {
                match self.get_expr_type(alvo, namespace_atual, classe_atual, escopo_vars) {
                    Tipo::Delegado(fqn) => self
                        .assinatura_delegado(&fqn)
                        .map(|(_, r)| r)
                        .unwrap_or(Tipo::Inferido),
                    Tipo::Funcao(_, ret) => *ret,
                    _ => Tipo::Inferido,
                }
            }
            Expressao::ChamadaMetodo(obj, metodo, _) => {
                let obj_tipo = self.get_expr_type(obj, namespace_atual, classe_atual, escopo_vars);
                match obj_tipo {
                    Tipo::Delegado(fqn) if metodo == "Invocar" => self
                        .assinatura_delegado(&fqn)
                        .map(|(_, r)| r)
                        .unwrap_or(Tipo::Inferido),
                    Tipo::Funcao(_, ret) if metodo == "Invocar" => *ret,
                    Tipo::Classe(nome_cls) => {
                        let ns_cls = self.get_namespace_from_full_name(&nome_cls);
                        if let Some(ci) = self.resolved_classes.get(&nome_cls) {
                            if let Some(m) = ci.methods.get(metodo) {
                                return m
                                    .tipo_retorno
                                    .as_ref()
                                    .map(|r| self.normalize_tipo_ro(r, &ns_cls).0)
                                    .unwrap_or(Tipo::Vazio);
                            }
                            if let Some(prop) = ci.properties.iter().find(|p| p.nome == *metodo) {
                                if let Tipo::Delegado(fqn) = self.normalize_tipo_ro(&prop.tipo, &ns_cls).0 {
                                    if let Some((_, ret)) = self.assinatura_delegado(&fqn) {
                                        return ret;
                                    }
                                }
                            }
                            if let Some(field) = ci.fields.iter().find(|f| f.nome == *metodo) {
                                if let Tipo::Delegado(fqn) = self.normalize_tipo_ro(&field.tipo, &ns_cls).0 {
                                    if let Some((_, ret)) = self.assinatura_delegado(&fqn) {
                                        return ret;
                                    }
                                }
                            }
                        }
                        Tipo::Inferido
                    }
                    _ => Tipo::Inferido,
                }
            }
            _ => Tipo::Inferido,
        }
    }

    pub(crate) fn normalize_tipo_ro(&self, t: &Tipo, namespace_atual: &str) -> (Tipo, Vec<ErroCompilador>) {
        use Tipo::*;
        match t {
            Lista(inner) => {
                let (norm, errs) = self.normalize_tipo_ro(inner, namespace_atual);
                (Lista(Box::new(norm)), { errs })
            }
            Classe(n) => {
                // Check if it's a generic parameter
                for scope in self.generic_scope.iter().rev() {
                    if scope.contains(n) {
                        return (Generico(n.clone()), vec![]);
                    }
                }
                let fqn_enum = self.resolver_nome_enum(n, namespace_atual);
                if self.enums.contains_key(&fqn_enum) {
                    return (Enum(fqn_enum), vec![]);
                }
                let fqn_del = self.resolver_nome_delegado(n, namespace_atual);
                if self.delegados.contains_key(&fqn_del) {
                    return (Delegado(fqn_del), vec![]);
                }
                (
                    Classe(self.resolver_nome_classe(n, namespace_atual)),
                    vec![],
                )
            }
            Enum(n) => (Enum(self.resolver_nome_enum(n, namespace_atual)), vec![]),
            Delegado(n) => (Delegado(self.resolver_nome_delegado(n, namespace_atual)), vec![]),
            Aplicado { nome, args } => {
                // Check if it's a generic parameter
                for scope in self.generic_scope.iter().rev() {
                    if scope.contains(nome) {
                        return (Generico(nome.clone()), vec![]);
                    }
                }
                let fqn_cls = self.resolver_nome_classe(nome, namespace_atual);
                let fqn_iface = self.resolver_nome_interface(nome, namespace_atual);
                let (is_class, is_iface, resolved_name) = (
                    self.classes.contains_key(&fqn_cls),
                    self.interfaces.contains_key(&fqn_iface),
                    if self.classes.contains_key(&fqn_cls) {
                        fqn_cls.clone()
                    } else if self.interfaces.contains_key(&fqn_iface) {
                        fqn_iface.clone()
                    } else {
                        nome.clone()
                    },
                );
                let mut erros: Vec<ErroCompilador> = Vec::new();
                if is_class {
                    if let Some(decl) = self.classes.get(&fqn_cls) {
                        let expected = decl.generic_params.len();
                        if expected == 0 {
                            erros.push(ErroCompilador::novo(
                                TipoErro::Semântico,
                                format!(
                                "Tipo '{}' não é genérico, mas foi usado como '{}' com argumentos.",
                                fqn_cls, nome
                            ),
                            ));
                        } else if expected != args.len() {
                            erros.push(ErroCompilador::novo(
                                TipoErro::Semântico,
                                format!(
                                "Aridade genérica incorreta para '{}': esperados {}, recebidos {}.",
                                fqn_cls,
                                expected,
                                args.len()
                            ),
                            ));
                        }
                    }
                } else if is_iface {
                    if let Some(decl) = self.interfaces.get(&fqn_iface) {
                        let expected = decl.generic_params.len();
                        if expected == 0 {
                            erros.push(ErroCompilador::novo(
                                TipoErro::Semântico,
                                format!(
                                "Interface '{}' não é genérica, mas foi usada como '{}' com argumentos.",
                                fqn_iface, nome
                            )));
                        } else if expected != args.len() {
                            erros.push(ErroCompilador::novo(
                                TipoErro::Semântico,
                                format!(
                                "Aridade genérica incorreta para interface '{}': esperados {}, recebidos {}.",
                                fqn_iface, expected, args.len()
                            )));
                        }
                    }
                }

                let mut norm_args: Vec<Tipo> = Vec::new();
                for a in args.iter() {
                    let (na, mut e) = self.normalize_tipo_ro(a, namespace_atual);
                    norm_args.push(na);
                    erros.append(&mut e);
                }

                (
                    Aplicado {
                        nome: resolved_name,
                        args: norm_args,
                    },
                    erros,
                )
            }
            Funcao(params, ret) => {
                let mut erros = Vec::new();
                let mut norm_params: Vec<Tipo> = Vec::new();
                for p in params.iter() {
                    let (np, mut e) = self.normalize_tipo_ro(p, namespace_atual);
                    norm_params.push(np);
                    erros.append(&mut e);
                }
                let (nr, mut e2) = self.normalize_tipo_ro(ret, namespace_atual);
                erros.append(&mut e2);
                (Funcao(norm_params, Box::new(nr)), erros)
            }
            Opcional(inner) => {
                let (norm, errs) = self.normalize_tipo_ro(inner, namespace_atual);
                (Opcional(Box::new(norm)), { errs })
            }
            other => (other.clone(), vec![]),
        }
    }

    pub(crate) fn validar_argumentos_chamada(
        &mut self,
        nome_alvo: &str,
        params_esperados: &[Tipo],
        args: &[Expressao],
        namespace_atual: &str,
        classe_atual: Option<&String>,
        escopo_vars: &HashMap<String, Tipo>,
    ) {
        self.validar_chamada_com_opcionais(
            nome_alvo,
            params_esperados,
            params_esperados.len(),
            args,
            namespace_atual,
            classe_atual,
            escopo_vars,
        );
    }

    pub(crate) fn validar_chamada_com_opcionais(
        &mut self,
        nome_alvo: &str,
        params_esperados: &[Tipo],
        min_args: usize,
        args: &[Expressao],
        namespace_atual: &str,
        classe_atual: Option<&String>,
        escopo_vars: &HashMap<String, Tipo>,
    ) {
        if args.len() < min_args || args.len() > params_esperados.len() {
            self.erros.push(ErroCompilador::novo(
                TipoErro::Semântico,
                format!(
                    "'{}' esperava {} argumento(s), mas recebeu {}.",
                    nome_alvo,
                    params_esperados.len(),
                    args.len()
                ),
            ));
            for arg in args {
                self.inferir_tipo_expressao(arg, namespace_atual, classe_atual, escopo_vars);
            }
            return;
        }
        for (i, arg) in args.iter().enumerate() {
            let p_tipo = &params_esperados[i];
            let t_arg = self.verificar_expressao_com_tipo_esperado(
                arg,
                p_tipo,
                namespace_atual,
                classe_atual,
                escopo_vars,
            );
            if t_arg != Tipo::Inferido && !self.tipos_compativeis_atribuicao(p_tipo, &t_arg) {
                self.erros.push(ErroCompilador::novo(
                    TipoErro::Semântico,
                    format!(
                        "Argumento {} incompatível na chamada '{}': esperado {}, recebido {}.",
                        i + 1,
                        nome_alvo,
                        p_tipo,
                        t_arg
                    ),
                ));
            }
        }
    }

    /// Infere o tipo de `expr` levando em conta o tipo esperado (necessário para conversão
    /// implícita de grupo de métodos / funções em delegados, ex.: `Manipulador h = obj.Metodo;`).
    pub(crate) fn verificar_expressao_com_tipo_esperado(
        &mut self,
        expr: &Expressao,
        esperado: &Tipo,
        namespace_atual: &str,
        classe_atual: Option<&String>,
        escopo_vars: &HashMap<String, Tipo>,
    ) -> Tipo {
        let assinatura_esperada: Option<(Vec<Tipo>, Tipo)> = match esperado {
            Tipo::Delegado(fqn_del) => self.assinatura_delegado(fqn_del),
            Tipo::Funcao(params, ret) => Some((params.clone(), (**ret).clone())),
            _ => None,
        };

        if let Some((params_esp, ret_esp)) = assinatura_esperada {
            match expr {
                Expressao::Identificador(nome) => {
                    let eh_var_local = escopo_vars.contains_key(nome);
                    let eh_membro_classe = classe_atual.map_or(false, |c| {
                        self.resolved_classes.get(c).map_or(false, |ci| {
                            ci.properties.iter().any(|p| p.nome == *nome)
                                || ci.fields.iter().any(|f| f.nome == *nome)
                        })
                    });
                    if !eh_var_local && !eh_membro_classe {
                        // 1) Método da classe atual sem `este.`
                        if let Some(c_fqn) = classe_atual {
                            if let Some(metodo) = self
                                .resolved_classes
                                .get(c_fqn)
                                .and_then(|ci| ci.methods.get(nome).copied())
                            {
                                let ns_c = self.get_namespace_from_full_name(c_fqn);
                                let params_m: Vec<Tipo> = metodo
                                    .parametros
                                    .iter()
                                    .map(|p| self.normalize_tipo_ro(&p.tipo, &ns_c).0)
                                    .collect();
                                let ret_m = metodo
                                    .tipo_retorno
                                    .as_ref()
                                    .map(|r| self.normalize_tipo_ro(r, &ns_c).0)
                                    .unwrap_or(Tipo::Vazio);
                                self.validar_assinatura_delegado(
                                    nome,
                                    &params_m,
                                    &ret_m,
                                    &params_esp,
                                    &ret_esp,
                                    esperado,
                                );
                                return esperado.clone();
                            }
                        }

                        // 2) Função livre no namespace / global
                        let fqn_fn = self.resolver_nome_funcao(nome, namespace_atual);
                        if let Some(Declaracao::DeclaracaoFuncao(func)) =
                            self.simbolos_namespaces.get(&fqn_fn).copied()
                        {
                            let ns_f = self.get_namespace_from_full_name(&fqn_fn);
                            let params_f: Vec<Tipo> = func
                                .parametros
                                .iter()
                                .map(|p| self.normalize_tipo_ro(&p.tipo, &ns_f).0)
                                .collect();
                            let ret_f = func
                                .tipo_retorno
                                .as_ref()
                                .map(|r| self.normalize_tipo_ro(r, &ns_f).0)
                                .unwrap_or(Tipo::Vazio);
                            self.validar_assinatura_delegado(
                                nome,
                                &params_f,
                                &ret_f,
                                &params_esp,
                                &ret_esp,
                                esperado,
                            );
                            return esperado.clone();
                        }
                    }
                }
                Expressao::AcessoMembro(obj_expr, membro_nome) => {
                    let mut is_static_access = false;
                    let obj_tipo = if let Expressao::Identificador(nome_id) = obj_expr.as_ref() {
                        if !escopo_vars.contains_key(nome_id) {
                            let is_member = classe_atual
                                .and_then(|c| self.resolved_classes.get(c))
                                .map_or(false, |info| {
                                    info.properties.iter().any(|p| p.nome == *nome_id)
                                        || info.fields.iter().any(|f| f.nome == *nome_id)
                                });
                            let fqn_cls = self.resolver_nome_classe(nome_id, namespace_atual);
                            if !is_member && self.classes.contains_key(&fqn_cls) {
                                is_static_access = true;
                                Tipo::Classe(fqn_cls)
                            } else {
                                self.inferir_tipo_expressao(
                                    obj_expr,
                                    namespace_atual,
                                    classe_atual,
                                    escopo_vars,
                                )
                            }
                        } else {
                            self.inferir_tipo_expressao(
                                obj_expr,
                                namespace_atual,
                                classe_atual,
                                escopo_vars,
                            )
                        }
                    } else {
                        self.inferir_tipo_expressao(
                            obj_expr,
                            namespace_atual,
                            classe_atual,
                            escopo_vars,
                        )
                    };

                    if let Tipo::Classe(ref nome_classe) = obj_tipo {
                        if let Some(class_info) = self.resolved_classes.get(nome_classe).cloned() {
                            let eh_campo_ou_prop = class_info
                                .properties
                                .iter()
                                .any(|p| p.nome == *membro_nome)
                                || class_info.fields.iter().any(|f| f.nome == *membro_nome);
                            if !eh_campo_ou_prop {
                                if let Some(metodo) = class_info.methods.get(membro_nome).copied() {
                                    if metodo.eh_estatica && !is_static_access {
                                        self.erros.push(ErroCompilador::novo(
                                            TipoErro::Semântico,
                                            format!(
                                                "O método '{}' de '{}' é estático e não pode ser convertido para delegado a partir de uma instância.",
                                                membro_nome, nome_classe
                                            ),
                                        ));
                                    } else if !metodo.eh_estatica && is_static_access {
                                        self.erros.push(ErroCompilador::novo(
                                            TipoErro::Semântico,
                                            format!(
                                                "O método '{}' de '{}' não é estático e requer uma instância para conversão em delegado.",
                                                membro_nome, nome_classe
                                            ),
                                        ));
                                    }

                                    let is_private = metodo.modificador == ModificadorAcesso::Privado;
                                    let is_protected =
                                        metodo.modificador == ModificadorAcesso::Protegido;
                                    let inside_same =
                                        classe_atual.map_or(false, |c| c == nome_classe);
                                    let inside_sub = classe_atual
                                        .map_or(false, |c| self.is_subclass_of(c, nome_classe));
                                    if (is_private && !inside_same)
                                        || (is_protected && !inside_same && !inside_sub)
                                    {
                                        self.erros.push(ErroCompilador::novo(
                                            TipoErro::Semântico,
                                            format!(
                                                "O método '{}' de '{}' é inacessível para conversão em delegado.",
                                                membro_nome, nome_classe
                                            ),
                                        ));
                                    }

                                    let ns_c = self.get_namespace_from_full_name(nome_classe);
                                    let params_m: Vec<Tipo> = metodo
                                        .parametros
                                        .iter()
                                        .map(|p| self.normalize_tipo_ro(&p.tipo, &ns_c).0)
                                        .collect();
                                    let ret_m = metodo
                                        .tipo_retorno
                                        .as_ref()
                                        .map(|r| self.normalize_tipo_ro(r, &ns_c).0)
                                        .unwrap_or(Tipo::Vazio);
                                    self.validar_assinatura_delegado(
                                        &format!("{}.{}", nome_classe, membro_nome),
                                        &params_m,
                                        &ret_m,
                                        &params_esp,
                                        &ret_esp,
                                        esperado,
                                    );
                                    return esperado.clone();
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        self.inferir_tipo_expressao(expr, namespace_atual, classe_atual, escopo_vars)
    }

    fn validar_assinatura_delegado(
        &mut self,
        nome_alvo: &str,
        params_alvo: &[Tipo],
        ret_alvo: &Tipo,
        params_esp: &[Tipo],
        ret_esp: &Tipo,
        delegado_tipo: &Tipo,
    ) {
        if params_alvo != params_esp || ret_alvo != ret_esp {
            let fmt_sig = |ps: &[Tipo], r: &Tipo| -> String {
                let args = ps
                    .iter()
                    .map(|t| t.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({}) -> {}", args, r)
            };
            self.erros.push(ErroCompilador::novo(
                TipoErro::Semântico,
                format!(
                    "Nenhuma sobrecarga para '{}' corresponde ao delegado '{}' (esperado {}, encontrado {}).",
                    nome_alvo,
                    delegado_tipo,
                    fmt_sig(params_esp, ret_esp),
                    fmt_sig(params_alvo, ret_alvo)
                ),
            ));
        }
    }

}
