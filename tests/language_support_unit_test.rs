use compilador_portugues::ast::{Comando, Declaracao, Expressao};
use compilador_portugues::{CompiladorPortugues, Token, VerificadorTipos};
use logos::Logos;

fn parse(codigo: &str) -> compilador_portugues::Programa {
    let mut compilador = CompiladorPortugues::new();
    compilador
        .compilar_codigo(codigo)
        .unwrap_or_else(|erro| panic!("parse falhou:\n{}\n\ncodigo:\n{}", erro, codigo))
}

fn assert_typecheck_ok(codigo: &str) -> compilador_portugues::Programa {
    let programa = parse(codigo);
    let mut verificador = VerificadorTipos::new();
    verificador
        .verificar_programa(&programa)
        .unwrap_or_else(|erros| {
            let error_strings: Vec<String> = erros.iter().map(|e| e.mensagem.clone()).collect();
            panic!(
                "verificacao semantica falhou:\n{}\n\ncodigo:\n{}",
                error_strings.join("\n"),
                codigo
            )
        });
    programa
}

fn typecheck_errors(codigo: &str) -> Vec<String> {
    let programa = parse(codigo);
    let mut verificador = VerificadorTipos::new();
    let erros = verificador
        .verificar_programa(&programa)
        .expect_err("esperava erro semantico, mas o programa foi aceito");
    erros.iter().map(|e| e.mensagem.clone()).collect()
}

fn tokens(codigo: &str) -> Vec<Token> {
    Token::lexer(codigo)
        .map(|token| token.expect("token invalido"))
        .collect()
}

#[test]
fn lexer_reconhece_sintaxe_em_portugues() {
    let tokens = tokens(
        r#"usando espaco classe interface enumeração função retorne se senão enquanto para
           publico privado protegido estática abstrata redefinível sobrescreve
           novo este base obter definir verdadeiro falso inteiro texto booleano flutuante duplo decimal vazio
           "abc" $"ola {nome}" 10 1.5 2.5f 3.50m"#,
    );

    assert!(tokens.contains(&Token::TUsando));
    assert!(tokens.contains(&Token::TEspaco));
    assert!(tokens.contains(&Token::TClasse));
    assert!(tokens.contains(&Token::TInterface));
    assert!(tokens.contains(&Token::TEnumeracao));
    assert!(tokens.contains(&Token::TFuncao));
    assert!(tokens.contains(&Token::TSe));
    assert!(tokens.contains(&Token::TSenao));
    assert!(tokens.contains(&Token::TEnquanto));
    assert!(tokens.contains(&Token::TPara));
    assert!(tokens.contains(&Token::TPublico));
    assert!(tokens.contains(&Token::TPrivado));
    assert!(tokens.contains(&Token::TProtegido));
    assert!(tokens.contains(&Token::TEstatica));
    assert!(tokens.contains(&Token::TAbstrato));
    assert!(tokens.contains(&Token::TRedefinivel));
    assert!(tokens.contains(&Token::TSobrescreve));
    assert!(tokens.contains(&Token::TNovo));
    assert!(tokens.contains(&Token::TEste));
    assert!(tokens.contains(&Token::TBase));
    assert!(tokens.contains(&Token::TObter));
    assert!(tokens.contains(&Token::TDefinir));
    assert!(tokens.contains(&Token::TVerdadeiro));
    assert!(tokens.contains(&Token::TFalso));
    assert!(tokens.contains(&Token::TTipoInteiro));
    assert!(tokens.contains(&Token::TTipoTexto));
    assert!(tokens.contains(&Token::TTipoBooleano));
    assert!(tokens.contains(&Token::TTipoFlutuante));
    assert!(tokens.contains(&Token::TTipoDuplo));
    assert!(tokens.contains(&Token::TTipoDecimal));
    assert!(tokens.contains(&Token::TTipoVazio));
    assert!(tokens.contains(&Token::TString("abc".into())));
    assert!(tokens.contains(&Token::TStringInterpolada("ola {nome}".into())));
    assert!(tokens.contains(&Token::TInteiro(10)));
    assert!(tokens.contains(&Token::TDuploLiteral("1.5".into())));
    assert!(tokens.contains(&Token::TFlutuanteLiteral("2.5f".into())));
    assert!(tokens.contains(&Token::TDecimal("3.50m".into())));
}

#[test]
fn parser_modela_controle_de_fluxo_incluindo_para() {
    let programa = parse(
        r#"
função vazio Principal() {
    inteiro total = 0;
    para (var i = 0; i < 3;) {
        total = total + 1;
    }
}
"#,
    );

    let Declaracao::DeclaracaoFuncao(funcao) = &programa.declaracoes[0] else {
        panic!("esperava funcao top-level");
    };
    assert_eq!(funcao.nome, "Principal");
    assert!(matches!(funcao.corpo[1], Comando::Para(_, _, _, _)));
}

#[test]
fn typecheck_valida_para_com_init_condicao_corpo_e_incremento() {
    assert_typecheck_ok(
        r#"
função vazio Principal() {
    var total = 0;

    para (inteiro i = 0; i < 5; i = i + 1) {
        total = total + i;
    }

    var j = 0;
    para (j = 0; j < 3; j = j + 1) {
        total = total + j;
    }

    para (var k = 0;; k = k + 1) {
        se (k >= 2) {
            retorne;
        }
    }
}
"#,
    );
}

#[test]
fn typecheck_rejeita_condicao_de_para_nao_booleana() {
    let erros = typecheck_errors(
        r#"
função vazio Principal() {
    para (var i = 0; i; i = i + 1) {
        imprima(i);
    }
}
"#,
    );

    assert!(
        erros.iter().any(|erro| {
            erro.contains("Condição 'para'") && erro.contains("booleano")
        }),
        "erro inesperado: {erros:?}"
    );
}

#[test]
fn typecheck_rejeita_init_de_para_com_tipo_incompativel() {
    let erros = typecheck_errors(
        r#"
função vazio Principal() {
    para (inteiro i = "texto"; i < 3; i = i + 1) {
        imprima(i);
    }
}
"#,
    );

    assert!(
        erros
            .iter()
            .any(|erro| erro.contains("Tipo da expressão") && erro.contains('i')),
        "erro inesperado: {erros:?}"
    );
}

#[test]
fn typecheck_rejeita_incremento_de_para_com_tipo_incompativel() {
    let erros = typecheck_errors(
        r#"
função vazio Principal() {
    para (var i = 0; i < 3; i = "texto") {
        imprima(i);
    }
}
"#,
    );

    assert!(
        erros
            .iter()
            .any(|erro| erro.contains("Atribuição de tipo inválido") && erro.contains('i')),
        "erro inesperado: {erros:?}"
    );
}

#[test]
fn typecheck_mantem_variavel_de_para_fora_do_escopo_do_loop() {
    let erros = typecheck_errors(
        r#"
função vazio Principal() {
    para (var i = 0; i < 3; i = i + 1) {
        imprima(i);
    }
    imprima(i);
}
"#,
    );

    assert!(
        erros
            .iter()
            .any(|erro| erro.contains("Identificador \"i\" não encontrado")),
        "erro inesperado: {erros:?}"
    );
}

#[test]
fn parser_e_tipos_reconhecem_async_await() {
    let programa = assert_typecheck_ok(
        r#"
assíncrona função inteiro calcular(inteiro valor) {
    retorne valor + 1;
}

função vazio Principal() {
    inteiro resultado = aguarde calcular(41);
}
"#,
    );

    let Declaracao::DeclaracaoFuncao(funcao) = &programa.declaracoes[0] else {
        panic!("esperava função assíncrona");
    };
    assert!(funcao.eh_assincrona);
    let Declaracao::DeclaracaoFuncao(principal) = &programa.declaracoes[1] else {
        panic!("esperava Principal");
    };
    assert!(matches!(
        principal.corpo[0],
        Comando::DeclaracaoVariavel(_, _, Some(Expressao::Aguarde(_)))
    ));
}

#[test]
fn typecheck_aceita_primitivos_operadores_var_condicional_enquanto_e_interpolacao() {
    assert_typecheck_ok(
        r#"
função vazio Principal() {
    inteiro a = 10;
    inteiro b = 5;
    flutuante f = 2.5f;
    duplo d = 3.5;
    decimal preco = 10.50m;
    booleano ativo = verdadeiro;
    texto nome = "Ana";
    var total = a + b * 2;

    se (total >= 20 && ativo) {
        imprima($"Nome: {nome}");
    } senão {
        imprima("menor");
    }

    enquanto (a < 12) {
        a = a + 1;
    }
}
"#,
    );
}

#[test]
fn typecheck_aceita_funcoes_metodos_propriedades_e_parametros_opcionais() {
    assert_typecheck_ok(
        r#"
publico classe Pessoa {
    publico texto Nome { obter; definir; }
    publico inteiro Idade { obter; definir; }

    publico Pessoa(texto nome, inteiro idade = 18) {
        Nome = nome;
        Idade = idade;
    }

    publico texto Apresentar(texto prefixo = "Nome") {
        retorne $"{prefixo}: {Nome}";
    }
}

publico função texto saudacao(texto nome = "mundo") {
    retorne "Ola " + nome;
}

função vazio Principal() {
    var p = novo Pessoa("Ana");
    p.Nome = "Maria";
    imprima(p.Apresentar());
    imprima(saudacao());
}
"#,
    );
}

#[test]
fn typecheck_aceita_classes_heranca_base_e_override() {
    assert_typecheck_ok(
        r#"
publico classe Animal {
    publico texto Nome { obter; definir; }

    publico Animal(texto nome) {
        Nome = nome;
    }

    publico redefinível texto Falar() {
        retorne "som";
    }
}

publico classe Cachorro : Animal {
    publico Cachorro(texto nome) : base(nome) {
    }

    publico sobrescreve texto Falar() {
        retorne "au";
    }
}

função vazio Principal() {
    Animal a = novo Cachorro("Tobi");
    imprima(a.Falar());
}
"#,
    );
}

#[test]
fn typecheck_aceita_interfaces_arrays_indexacao_e_tamanho() {
    assert_typecheck_ok(
        r#"
publico interface IFalante {
    publico vazio Falar();
}

publico classe Pessoa : IFalante {
    publico vazio Falar() {
        imprima("oi");
    }
}

publico classe Robo : IFalante {
    publico vazio Falar() {
        imprima("beep");
    }
}

função vazio Principal() {
    var falantes = [novo Pessoa(), novo Robo()];
    inteiro quantidade = falantes.tamanho;
    falantes[0].Falar();
    imprima(quantidade);
}
"#,
    );
}

#[test]
fn parser_preserva_declaracoes_genericas() {
    let programa = parse(
        r#"
publico interface IRepositorio<T> {
    publico T Obter(inteiro id);
}

publico classe Caixa<T> {
    privado T valor;

    publico Caixa(T inicial) {
        valor = inicial;
    }

    publico T Obter() {
        retorne valor;
    }
}
"#,
    );

    let Declaracao::DeclaracaoInterface(interface) = &programa.declaracoes[0] else {
        panic!("esperava interface generica");
    };
    assert_eq!(interface.nome, "IRepositorio");
    assert_eq!(interface.generic_params, ["T"]);

    let Declaracao::DeclaracaoClasse(classe) = &programa.declaracoes[1] else {
        panic!("esperava classe generica");
    };
    assert_eq!(classe.nome, "Caixa");
    assert_eq!(classe.generic_params, ["T"]);
}

#[test]
fn typecheck_aceita_enumeracoes_e_rejeita_mistura_de_enums() {
    assert_typecheck_ok(
        r#"
enumeração Cor {
    Vermelho, Verde
}

função vazio Principal() {
    Cor cor = Cor.Verde;
    se (cor == Cor.Verde) {
        imprima("ok");
    }
}
"#,
    );

    let erros = typecheck_errors(
        r#"
enumeração Cor {
    Vermelho, Verde
}

enumeração Status {
    Aberto, Fechado
}

função vazio Principal() {
    Cor cor = Status.Aberto;
}
"#,
    );
    assert!(
        erros
            .iter()
            .any(|erro| erro.contains("não corresponde") || erro.contains("Tipo da expressão")),
        "erro inesperado: {erros:?}"
    );
}

#[test]
fn typecheck_rejeita_classe_que_nao_implementa_interface() {
    let erros = typecheck_errors(
        r#"
publico interface IFalante {
    publico vazio Falar();
}

publico classe Pessoa : IFalante {
}
"#,
    );

    assert!(
        erros
            .iter()
            .any(|erro| erro.contains("não implementa") || erro.contains("Falar")),
        "erro inesperado: {erros:?}"
    );
}

#[test]
fn typecheck_rejeita_atribuicao_com_tipo_incompativel() {
    let erros = typecheck_errors(
        r#"
função vazio Principal() {
    inteiro idade = "trinta";
}
"#,
    );

    assert!(
        erros
            .iter()
            .any(|erro| erro.contains("não corresponde") || erro.contains("Tipo da expressão")),
        "erro inesperado: {erros:?}"
    );
}

#[test]
fn ast_representa_arrays_com_var_literal_e_indexacao() {
    let programa = assert_typecheck_ok(
        r#"
função vazio Principal() {
    var numeros = [1, 2, 3];
    inteiro primeiro = numeros[0];
}
"#,
    );

    let Declaracao::DeclaracaoFuncao(funcao) = &programa.declaracoes[0] else {
        panic!("esperava funcao top-level");
    };
    let Comando::DeclaracaoVar(_, Expressao::ListaLiteral(itens)) = &funcao.corpo[0] else {
        panic!("esperava declaracao de array com literal");
    };

    assert_eq!(itens.len(), 3);
}

#[test]
fn typecheck_aceita_nova_para_instanciacao() {
    assert_typecheck_ok(
        r#"
publico classe Pessoa {
    publico texto Nome { obter; definir; }

    publico Pessoa(texto nome) {
        Nome = nome;
    }
}

função vazio Principal() {
    var p = nova Pessoa("Maria");
    imprima(p.Nome);
}
"#,
    );
}

#[test]
fn lexer_reconhece_nova_e_novo() {
    let tokens = tokens("novo nova");
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens[0], Token::TNovo);
    assert_eq!(tokens[1], Token::TNovo);
}

// ============================================================
// Testes de controle de acesso a membros (semântica C#)
// ============================================================

/// Chamar método PRIVADO de fora da classe deve gerar erro de compilação.
#[test]
fn metodo_privado_inacessivel_externamente() {
    let erros = typecheck_errors(
        r#"
classe Pessoa {
    publico texto Nome;

    publico Pessoa(texto nome) {
        Nome = nome;
    }

    vazio Segredo() {
        imprima("segredo");
    }
}

função vazio Principal() {
    var p = nova Pessoa("João");
    p.Segredo();
}
"#,
    );
    assert!(
        erros
            .iter()
            .any(|e| e.contains("Segredo") && e.contains("inacess")),
        "Esperava erro de inacessibilidade para método privado, mas erros foram: {:?}",
        erros
    );
}

/// Chamar método PRIVADO de dentro da própria classe deve ser permitido.
#[test]
fn metodo_privado_acessivel_internamente() {
    assert_typecheck_ok(
        r#"
classe Conta {
    privado inteiro Saldo;

    publico Conta(inteiro inicial) {
        Saldo = inicial;
    }

    vazio AjustarSaldo(inteiro valor) {
        Saldo = Saldo + valor;
    }

    publico vazio Depositar(inteiro valor) {
        este.AjustarSaldo(valor);
    }
}

função vazio Principal() {
    var c = nova Conta(100);
    c.Depositar(50);
}
"#,
    );
}

/// Chamar método PROTEGIDO de código externo (não subclasse) deve gerar erro.
#[test]
fn metodo_protegido_inacessivel_externamente() {
    let erros = typecheck_errors(
        r#"
classe Animal {
    protegido vazio Respirar() {
        imprima("respirando");
    }
}

função vazio Principal() {
    var a = novo Animal();
    a.Respirar();
}
"#,
    );
    assert!(
        erros
            .iter()
            .any(|e| e.contains("Respirar") && e.contains("inacess")),
        "Esperava erro de inacessibilidade para método protegido, mas erros foram: {:?}",
        erros
    );
}

/// Chamar método PROTEGIDO de dentro de uma subclasse deve ser permitido.
#[test]
fn metodo_protegido_acessivel_em_subclasse() {
    assert_typecheck_ok(
        r#"
classe Animal {
    protegido vazio Respirar() {
        imprima("respirando");
    }
}

classe Cachorro : Animal {
    publico vazio Latir() {
        este.Respirar();
    }
}

função vazio Principal() {
    var c = novo Cachorro();
    c.Latir();
}
"#,
    );
}

/// Chamar método PÚBLICO de fora da classe deve ser permitido.
#[test]
fn metodo_publico_acessivel_externamente() {
    assert_typecheck_ok(
        r#"
classe Calculadora {
    publico inteiro Somar(inteiro a, inteiro b) {
        retorne a + b;
    }
}

função vazio Principal() {
    var calc = nova Calculadora();
    var resultado = calc.Somar(2, 3);
    imprima(resultado);
}
"#,
    );
}

/// Acessar CAMPO privado de fora da classe deve gerar erro de compilação.
#[test]
fn campo_privado_inacessivel_externamente() {
    let erros = typecheck_errors(
        r#"
classe ContaBancaria {
    privado inteiro Saldo;

    publico ContaBancaria(inteiro inicial) {
        Saldo = inicial;
    }
}

função vazio Principal() {
    var conta = nova ContaBancaria(500);
    imprima(conta.Saldo);
}
"#,
    );
    assert!(
        erros
            .iter()
            .any(|e| e.contains("Saldo") && e.contains("inacess")),
        "Esperava erro de inacessibilidade para campo privado, mas erros foram: {:?}",
        erros
    );
}

/// Acessar método não-estático diretamente da classe deve gerar erro.
#[test]
fn metodo_instancia_chamado_na_classe_deve_falhar() {
    let erros = typecheck_errors(
        r#"
classe Matematica {
    publico inteiro Somar(inteiro a, inteiro b) {
        retorne a + b;
    }
}

função vazio Principal() {
    imprima(Matematica.Somar(2, 3));
}
"#,
    );
    assert!(
        erros.iter().any(|e| e.contains("instância") || e.contains("estático")),
        "Esperava erro indicando que método de instância não pode ser chamado na classe, erros: {:?}",
        erros
    );
}

/// Acessar método estático a partir de uma instância deve gerar erro.
#[test]
fn metodo_estatico_chamado_na_instancia_deve_falhar() {
    let erros = typecheck_errors(
        r#"
classe Matematica {
    publico estática inteiro Multiplicar(inteiro a, inteiro b) {
        retorne a * b;
    }
}

função vazio Principal() {
    var m = nova Matematica();
    imprima(m.Multiplicar(2, 3));
}
"#,
    );
    assert!(
        erros.iter().any(|e| e.contains("estático") || e.contains("instância")),
        "Esperava erro indicando que método estático não pode ser chamado na instância, erros: {:?}",
        erros
    );
}

/// Atribuir a uma propriedade somente-leitura (sem 'definir') deve gerar erro.
#[test]
fn propriedade_somente_leitura_nao_pode_ser_atribuida() {
    let erros = typecheck_errors(
        r#"
classe Pessoa {
    publico texto Nome { obter; }

    publico Pessoa(texto nome) {
        Nome = nome;
    }
}

função vazio Principal() {
    var p = nova Pessoa("João");
    p.Nome = "Maria"; // Erro esperado
}
"#,
    );
    assert!(
        erros.iter().any(|e| e.contains("somente leitura")
            || e.contains("definir")
            || e.contains("read-only")),
        "Esperava erro indicando que a propriedade é somente leitura, erros: {:?}",
        erros
    );
}

#[test]
fn lexer_reconhece_keywords_de_excecao() {
    let tokens = tokens("tente capture finalmente falhe quando");

    assert!(tokens.contains(&Token::TTente));
    assert!(tokens.contains(&Token::TCapture));
    assert!(tokens.contains(&Token::TFinalmente));
    assert!(tokens.contains(&Token::TFalhe));
    assert!(tokens.contains(&Token::TQuando));
}

#[test]
fn parser_modela_tente_capture_finalmente_e_falhe() {
    let programa = parse(
        r#"
função vazio Principal() {
    tente {
        imprima("dentro");
        falhe "ops";
    } capture (ErroIo e) quando (e.Codigo == 2) {
        imprima(e.Mensagem);
    } capture () {
        imprima("qualquer");
    } finalmente {
        imprima("fim");
    }
}
"#,
    );

    let Declaracao::DeclaracaoFuncao(funcao) = &programa.declaracoes[0] else {
        panic!("esperava funcao top-level");
    };

    let Comando::Tente {
        bloco,
        captures,
        bloco_finalmente,
    } = &funcao.corpo[0]
    else {
        panic!("esperava Comando::Tente, obtido: {:?}", funcao.corpo[0]);
    };

    assert_eq!(bloco.len(), 2);
    assert!(matches!(bloco[1], Comando::Falhe(Some(_))));
    assert_eq!(captures.len(), 2);
    assert_eq!(captures[0].nome.as_deref(), Some("e"));
    assert!(captures[0].filtro.is_some());
    assert!(captures[1].tipo.is_none());
    assert!(bloco_finalmente.is_some());
}

#[test]
fn typecheck_exige_capture_ou_finalmente_no_tente() {
    let erros = typecheck_errors(
        r#"
função vazio Principal() {
    tente {
        imprima("nada");
    }
}
"#,
    );
    assert!(
        erros.iter().any(|e| e.contains("tente")),
        "Esperava erro sobre 'tente' sem capture/finalmente, erros: {:?}",
        erros
    );
}

#[test]
fn typecheck_tente_com_capture_e_finalmente_ok() {
    assert_typecheck_ok(
        r#"
função vazio Principal() {
    tente {
        imprima("dentro");
    } capture () {
        imprima("erro");
    } finalmente {
        imprima("fim");
    }
}
"#,
    );
}

// ============================================================
// Testes de segurança (auditoria): exceções, [Nativo], codegen
// ============================================================

#[test]
fn falhe_com_tipo_invalido_e_rejeitado() {
    let erros = typecheck_errors(
        r#"
função vazio Principal() {
    tente {
        falhe 42;
    } capture () {
        imprima("erro");
    }
}
"#,
    );
    assert!(
        erros.iter().any(|e| e.contains("falhe")),
        "Esperava erro sobre 'falhe' com tipo inválido, erros: {:?}",
        erros
    );
}

#[test]
fn falhe_sem_expressao_fora_de_tente_e_rejeitado() {
    let erros = typecheck_errors(
        r#"
função vazio Principal() {
    falhe;
}
"#,
    );
    assert!(
        erros.iter().any(|e| e.contains("falhe")),
        "Esperava erro sobre 'falhe;' fora de contexto, erros: {:?}",
        erros
    );
}

#[test]
fn capture_com_tipo_nao_excecao_e_rejeitado() {
    let erros = typecheck_errors(
        r#"
função vazio Principal() {
    tente {
        imprima("dentro");
    } capture (inteiro e) {
        imprima("erro");
    }
}
"#,
    );
    assert!(
        erros.iter().any(|e| e.contains("capture")),
        "Esperava erro sobre tipo de 'capture' inválido, erros: {:?}",
        erros
    );
}

#[test]
fn capture_inalcancavel_apos_tipo_mais_geral_e_rejeitado() {
    let erros = typecheck_errors(
        r#"
classe Erro {
}

classe ErroIo : Erro {
}

função vazio Principal() {
    tente {
        imprima("dentro");
    } capture (Erro e) {
        imprima("generico");
    } capture (ErroIo e2) {
        imprima("especifico");
    }
}
"#,
    );
    assert!(
        erros.iter().any(|e| e.contains("inalcançável")),
        "Esperava erro de capture inalcançável, erros: {:?}",
        erros
    );
}

#[test]
fn capture_nao_erro_ou_derivado_e_rejeitado() {
    let erros = typecheck_errors(
        r#"
classe Erro {
}

classe Pessoa {
}

função vazio Principal() {
    tente {
        imprima("dentro");
    } capture (Pessoa p) {
        imprima("erro");
    }
}
"#,
    );
    assert!(
        erros.iter().any(|e| e.contains("Erro") || e.contains("capture")),
        "Esperava erro sobre tipo de 'capture' não relacionado, erros: {:?}",
        erros
    );
}

#[test]
fn nativo_proibido_em_classe_fora_da_stdlib() {
    let erros = typecheck_errors(
        r#"
classe Foo {
    [Nativo("Console::EscreverLinha")]
    publico estática externo texto Bar();
}
"#,
    );
    assert!(
        erros.iter().any(|e| e.contains("Nativo")),
        "Esperava erro proibindo [Nativo] fora da stdlib, erros: {:?}",
        erros
    );
}

#[test]
fn nativo_com_chave_invalida_e_rejeitado() {
    let erros = typecheck_errors(
        "classe Foo {\n    [Nativo(\"Console::Escrever Linha\")]\n    publico estática externo texto Bar();\n}\n",
    );
    assert!(
        erros.iter().any(|e| e.contains("Nativo")),
        "Esperava erro sobre chave nativa inválida, erros: {:?}",
        erros
    );
}

#[test]
fn codegen_excecoes_bytecode_e_cil_ok() {
    let programa = assert_typecheck_ok(
        r#"
função vazio Principal() {
    tente {
        imprima("dentro");
    } finalmente {
        imprima("fim");
    }
}
"#,
    );

    let mut verificador = VerificadorTipos::new();
    verificador.verificar_programa(&programa).unwrap();

    assert!(compilador_portugues::codegen::programa_usa_excecoes(&programa));

    // Bytecode suporta exceções (A.3.5): a geração deve suceder.
    let mut gerador = compilador_portugues::GeradorCodigo::new().unwrap();
    let resultado = gerador.gerar_bytecode(&programa, &verificador, "teste_excecao");
    assert!(
        resultado.is_ok(),
        "Backend bytecode deveria gerar .pbc com exceções: {:?}",
        resultado.err()
    );

    // CIL também suporta exceções (A.3.7): a geração deve suceder.
    let mut gerador_cil = compilador_portugues::GeradorCodigo::new().unwrap();
    let resultado_cil = gerador_cil.gerar_cil(&programa, &verificador, "teste_excecao");
    assert!(
        resultado_cil.is_ok(),
        "Backend CIL deveria gerar .il com exceções: {:?}",
        resultado_cil.err()
    );
}

#[test]
fn lexer_reconhece_cada_e_em() {
    let tokens = tokens("para cada (item em colecao)");
    assert!(tokens.contains(&Token::TPara));
    assert!(tokens.contains(&Token::TCada));
    assert!(tokens.contains(&Token::TEm));
}

#[test]
fn parser_modela_para_cada() {
    let programa = parse(
        "var nums = [1, 2, 3];\npara cada (n em nums) { imprima(n); }\n",
    );
    let para_cada = programa.declaracoes.iter().find_map(|d| {
        if let Declaracao::Comando(Comando::ParaCada { nome, .. }) = d {
            Some(nome.clone())
        } else {
            None
        }
    });
    assert_eq!(para_cada.as_deref(), Some("n"));
}

#[test]
fn typecheck_aceita_para_cada_em_lista_e_array() {
    assert_typecheck_ok(
        r#"
função vazio Principal() {
    var nums = [10, 20, 30];
    var soma = 0;
    para cada (n em nums) {
        soma = soma + n;
    }
    var arr = novo inteiro[3];
    para cada (x em arr) {
        imprima(x);
    }
}
"#,
    );
}

#[test]
fn typecheck_rejeita_para_cada_em_nao_colecao() {
    let erros = typecheck_errors(
        r#"
função vazio Principal() {
    var n = 5;
    para cada (x em n) {
        imprima(x);
    }
}
"#,
    );
    assert!(
        erros.iter().any(|e| e.contains("para cada")),
        "Esperava erro sobre 'para cada' em não coleção, erros: {:?}",
        erros
    );
}

#[test]
fn lexer_e_parser_reconhecem_delegado_e_chamada_indireta() {
    let toks = tokens("publico delegado Manipulador(inteiro x);");
    assert!(toks.contains(&Token::TPublico));
    assert!(toks.contains(&Token::TDelegado));

    let programa = parse(
        r#"
delegado Manipulador(inteiro x);
publico delegado inteiro Operacao<T>(T a, inteiro b);
função Manipulador Obter() { retorne nulo; }
função vazio Principal() {
    (Obter())(42);
}
"#,
    );
    let delegados: Vec<&str> = programa
        .declaracoes
        .iter()
        .filter_map(|d| match d {
            Declaracao::DeclaracaoDelegado(dd) => Some(dd.nome.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(delegados, vec!["Manipulador", "Operacao"]);

    let tem_chamada_indireta = programa.declaracoes.iter().any(|d| match d {
        Declaracao::DeclaracaoFuncao(f) => f.corpo.iter().any(|cmd| {
            matches!(
                cmd,
                Comando::Expressao(Expressao::ChamadaIndireta(_, _))
            )
        }),
        _ => false,
    });
    assert!(tem_chamada_indireta);
}

#[test]
fn typecheck_aceita_delegado_conversoes_e_chamada_indireta() {
    assert_typecheck_ok(
        r#"
delegado Manipulador(inteiro x);
publico delegado inteiro Transformador(inteiro x);

função vazio Imprimir(inteiro x) {
    imprima(x);
}

classe Calc {
    publico inteiro Base { obter; definir; }
    publico Calc(inteiro b) { este.Base = b; }
    publico inteiro Somar(inteiro x) { retorne este.Base + x; }
    publico estática inteiro Dobrar(inteiro x) { retorne x * 2; }
}

classe Receptor {
    publico Manipulador AoExecutar;
}

função inteiro Aplicar(inteiro v, Transformador op) {
    retorne op(v);
}

função Transformador Escolher() {
    retorne Calc.Dobrar;
}

função vazio Principal() {
    Manipulador d1 = Imprimir;
    Manipulador d2 = novo Manipulador(Imprimir);
    d1(10);
    d2.Invocar(20);

    Calc c = novo Calc(5);
    Transformador t1 = c.Somar;
    Transformador t2 = Calc.Dobrar;
    inteiro a = t1(3);
    inteiro b = Aplicar(4, t2);
    inteiro d = (Escolher())(6);

    Receptor r = novo Receptor();
    r.AoExecutar = Imprimir;
    r.AoExecutar(a + b + d);
}
"#,
    );
}

#[test]
fn typecheck_rejeita_assinatura_incompativel_e_nulo_invalido_em_delegado() {
    let erros_assinatura = typecheck_errors(
        r#"
delegado Manipulador(inteiro x);
função vazio Errada(texto s) { imprima(s); }
função vazio Principal() {
    Manipulador d = Errada;
}
"#,
    );
    assert!(
        !erros_assinatura.is_empty(),
        "Esperava erro de compatibilidade de assinatura no delegado"
    );

    let erros_retorno = typecheck_errors(
        r#"
delegado inteiro Transformador(inteiro x);
função vazio SemRetorno(inteiro x) { imprima(x); }
função vazio Principal() {
    Transformador t = SemRetorno;
}
"#,
    );
    assert!(
        !erros_retorno.is_empty(),
        "Esperava erro de tipo de retorno incompatível no delegado"
    );

    let erros_chamada = typecheck_errors(
        r#"
delegado Manipulador(inteiro x);
função vazio Imprimir(inteiro x) { imprima(x); }
função vazio Principal() {
    Manipulador d = Imprimir;
    d("texto");
}
"#,
    );
    assert!(
        !erros_chamada.is_empty(),
        "Esperava erro de tipo de argumento na invocação do delegado"
    );
}

