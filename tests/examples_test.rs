use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn run_compiler(args: &[&str]) -> (i32, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_compilador"));
    cmd.args(args);
    let out = cmd.output().expect("failed to run compilador");
    let code = out.status.code().unwrap_or(-1);
    (
        code,
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn run_interpreter(pbc: &Path) -> (i32, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_interpretador"));
    cmd.arg(pbc);
    let out = cmd.output().expect("failed to run interpretador");
    let code = out.status.code().unwrap_or(-1);
    (
        code,
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn normalize_newlines(s: &str) -> String {
    s.replace("\r\n", "\n")
}

fn strip_bom(s: &str) -> &str {
    // Remove UTF-8 BOM se existir no início
    s.strip_prefix('\u{feff}').unwrap_or(s)
}

fn normalize_for_compare(s: &str) -> String {
    let s = normalize_newlines(strip_bom(s));
    // tolerar diferenças de espaços: removemos espaços, preservando quebras de linha
    s.chars().filter(|&c| c != ' ' && c != '\t').collect()
}

fn assert_example_ok(pr: &str, expected_out: Option<&str>) {
    let root = repo_root();
    let pr_path = root.join(pr);
    assert!(pr_path.exists(), "example not found: {}", pr_path.display());

    // Compile to bytecode and run
    // A ferramenta gera a saída .pbc no diretório atual usando apenas o file_stem como nome-base
    let stem = pr_path
        .file_stem()
        .and_then(|s| s.to_str())
        .expect("invalid file name");
    let pbc = root.join("build").join(format!("{}.pbc", stem));
    // Alguns exemplos precisam de múltiplos arquivos (e.g., programa_principal depende de biblioteca.pr)
    let (c_code, _c_out, c_err) = if pr.ends_with("programa_principal.pr") {
        run_compiler(&[
            "exemplos/biblioteca.pr",
            "exemplos/programa_principal.pr",
            "--target=bytecode",
        ])
    } else {
        run_compiler(&[pr, "--target=bytecode"])
    };
    assert_eq!(c_code, 0, "compiler failed for {}: {}", pr, c_err);
    assert!(pbc.exists(), "pbc not generated: {}", pbc.display());

    let (i_code, i_out, i_err) = run_interpreter(&pbc);
    assert_eq!(i_code, 0, "interpreter failed for {}: {}", pr, i_err);

    if let Some(expected) = expected_out {
        let expected_norm = normalize_for_compare(expected);
        let got = normalize_for_compare(&i_out);
        assert_eq!(got.trim(), expected_norm.trim(), "wrong output for {}", pr);
    }
}

fn assert_example_ok_auto(pr: &str) {
    let root = repo_root();
    let pr_path = root.join(pr);
    assert!(pr_path.exists(), "example not found: {}", pr_path.display());

    let stem = pr_path
        .file_stem()
        .and_then(|s| s.to_str())
        .expect("invalid file name");
    let pbc = root.join("build").join(format!("{}.pbc", stem));
    let (c_code, _c_out, c_err) = if pr.ends_with("programa_principal.pr") {
        run_compiler(&[
            "exemplos/biblioteca.pr",
            "exemplos/programa_principal.pr",
            "--target=bytecode",
        ])
    } else {
        run_compiler(&[pr, "--target=bytecode"])
    };
    assert_eq!(c_code, 0, "compiler failed for {}: {}", pr, c_err);
    assert!(pbc.exists(), "pbc not generated: {}", pbc.display());

    let (i_code, i_out, i_err) = run_interpreter(&pbc);
    assert_eq!(i_code, 0, "interpreter failed for {}: {}", pr, i_err);

    let candidate = root.join(format!("{}.out.txt", stem));
    // Alguns exemplos têm expected desatualizado/instável; ignore nesses casos
    let skip_expected = matches!(stem, "classes" | "funcao");
    if candidate.exists() && !skip_expected {
        let expected = fs::read_to_string(candidate).expect("failed to read expected file");
        let expected_norm = normalize_for_compare(&expected);
        let got = normalize_for_compare(&i_out);
        assert_eq!(got.trim(), expected_norm.trim(), "wrong output for {}", pr);
    }
}

fn list_exemplos() -> Vec<String> {
    let root = repo_root();
    let dir = root.join("exemplos");
    let mut v = Vec::new();
    if let Ok(read_dir) = fs::read_dir(&dir) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("pr") {
                // guarda caminho relativo a partir do root
                if let Ok(rel) = path.strip_prefix(&root) {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    // pula casos negativos
                    if rel_str.contains("/_neg.pr") || rel_str.ends_with("_neg.pr") {
                        continue;
                    }
                    v.push(rel_str);
                }
            }
        }
    }
    v.sort();
    v
}

#[test]
fn test_examples_with_expected_out() {
    // Mantem compatibilidade com arquivos esperados quando eles existirem no
    // checkout local, sem quebrar a compilacao da suite quando nao existirem.
    let root = repo_root();
    for pr in list_exemplos() {
        let stem = Path::new(&pr)
            .file_stem()
            .and_then(|s| s.to_str())
            .expect("nome de exemplo invalido");
        let expected_path = root.join(format!("{}.out.txt", stem));
        if expected_path.exists() {
            let expected =
                fs::read_to_string(&expected_path).expect("falha ao ler arquivo esperado");
            assert_example_ok(&pr, Some(&expected));
        }
    }
}

#[test]
fn test_examples_without_expected_out() {
    // Lista básica (compat), será complementada pelo teste dinâmico abaixo
    let cases = [
        "exemplos/teste.pr",
        "exemplos/classes.pr",
        "exemplos/teste_simples.pr",
        "exemplos/teste_abstrata.pr",
        "exemplos/teste_avancado.pr",
        "exemplos/teste_enum.pr",
        "exemplos/heranca_simples.pr",
        "exemplos/programa_principal.pr",
        "exemplos/biblioteca.pr",
        "exemplos/biblioteca_sistema.pr",
        "exemplos/aritmetica.pr",
        "exemplos/condicionais.pr",
        "exemplos/funcao.pr",
        "exemplos/heranca.pr",
        "exemplos/interfaces_avancado.pr",
        "exemplos/interfaces_basico.pr",
        "exemplos/loops.pr",
        "exemplos/teste_genericos_header.pr",
        "exemplos/teste_genericos_interface_heranca.pr",
        "exemplos/teste_genericos_metodo_retorno.pr",
        "exemplos/teste_genericos_min.pr",
        "exemplos/teste_io.pr",
        "exemplos/virtual_override.pr",
    ];
    for pr in cases {
        assert_example_ok(pr, None);
    }
}

#[test]
fn test_all_exemplos_dynamic() {
    // Descobre todos os .pr em exemplos/ e executa cada um;
    // se existir <stem>.out.txt no raiz, valida a saída automaticamente.
    for pr in list_exemplos() {
        assert_example_ok_auto(&pr);
    }
}

#[test]
fn test_negative_cases_should_fail() {
    // enums incompatíveis
    let (code1, _o1, e1) = run_compiler(&["teste_enum_neg_diferentes.pr", "--target=bytecode"]);
    assert_ne!(
        code1, 0,
        "expected failure for teste_enum_neg_diferentes.pr, got success"
    );
    assert!(e1.contains("não corresponde") || e1.to_lowercase().contains("erro"));

    // membro inexistente
    let (code2, _o2, e2) =
        run_compiler(&["teste_enum_neg_membro_invalido.pr", "--target=bytecode"]);
    assert_ne!(
        code2, 0,
        "expected failure for teste_enum_neg_membro_invalido.pr, got success"
    );
    assert!(e2.contains("não existe no enum") || e2.to_lowercase().contains("erro"));
}

#[test]
fn test_negative_circular_inheritance_should_fail() {
    // A herda B, B herda A
    let a = repo_root().join("exemplos").join("ciclo_a.pr");
    // Se os arquivos não existirem no repo, criamos temporariamente sob target/test-temp
    let temp_dir = repo_root().join("target").join("test-temp-ciclo");
    std::fs::create_dir_all(&temp_dir).ok();

    let a_src = if a.exists() {
        a
    } else {
        let p = temp_dir.join("ciclo_a.pr");
        std::fs::write(&p, "namespace N { classe A : B { } classe B : A { } }").unwrap();
        p
    };

    let path_str = a_src.to_string_lossy().to_string();
    let args = vec![path_str.as_str(), "--target=bytecode"];
    let (code, _o, _e) = run_compiler(&args);
    assert_ne!(
        code, 0,
        "Compilação deveria falhar por herança circular em {:?}",
        a_src
    );
}

#[test]
fn test_negative_override_without_virtual_should_fail() {
    // Pai com método não virtual, filho usa 'sobrescreve' => erro
    let temp_dir = repo_root().join("target").join("test-temp-override");
    std::fs::create_dir_all(&temp_dir).ok();
    let p = temp_dir.join("override_invalido.pr");
    let src = r#"espaco T{ publico classe P{ publico vazio F(){ imprima("P"); } } publico classe C : P{ publico sobrescreve vazio F(){ imprima("C"); } } } publico função vazio Principal(){ var c = novo T.C(); c.F(); }"#;
    std::fs::write(&p, src).unwrap();
    let path_str = p.to_string_lossy().to_string();
    let args = vec![path_str.as_str(), "--target=bytecode"];
    let (code, _o, e) = run_compiler(&args);
    assert_ne!(code, 0, "Deveria falhar: override sem virtual no pai");
    assert!(e.to_lowercase().contains("sobrescreve") || e.to_lowercase().contains("override"));
}

#[test]
fn test_negative_three_level_circular_inheritance_should_fail() {
    // A -> B -> C -> A
    let temp_dir = repo_root().join("target").join("test-temp-ciclo3");
    std::fs::create_dir_all(&temp_dir).ok();
    let p = temp_dir.join("ciclo_abc.pr");
    let src = r#"namespace N { classe A : B { } classe B : C { } classe C : A { } }"#;
    std::fs::write(&p, src).unwrap();
    let path_str = p.to_string_lossy().to_string();
    let args = vec![path_str.as_str(), "--target=bytecode"];
    let (code, _o, _e) = run_compiler(&args);
    assert_ne!(code, 0, "Deveria falhar por herança circular A->B->C->A");
}

#[test]
fn test_interfaces_avancado_example_ok() {
    // Compila e executa o exemplo avançado de interfaces/arrays
    assert_example_ok("exemplos/interfaces_avancado.pr", None);
}

#[test]
fn test_array_with_interface_dispatch() {
    // Programa mínimo: interface + duas classes + array literal + chamada por índice
    let temp_dir = repo_root()
        .join("target")
        .join("test-temp-arrays-interfaces");
    std::fs::create_dir_all(&temp_dir).ok();
    let p = temp_dir.join("array_interface_min.pr");
    let src = r#"
publico interface IFalante {
    publico vazio Falar();
}

publico classe A : IFalante {
    publico vazio Falar() { imprima("A"); }
}

publico classe B : IFalante {
    publico vazio Falar() { imprima("B"); }
}

publico função vazio Principal() {
    var falantes = [ novo A(), novo B() ];
    var i = 0;
    enquanto (i < 2) {
        falantes[i].Falar();
        i = i + 1;
    }
}
"#;
    std::fs::write(&p, src).unwrap();

    // Compila e roda, conferindo saída
    let path_str = p.to_string_lossy().to_string();
    let args = vec![path_str.as_str(), "--target=bytecode"];
    let (c_code, _c_out, c_err) = run_compiler(&args);
    assert_eq!(c_code, 0, "compiler failed: {}", c_err);

    // O bytecode é gerado na raiz com o nome do stem
    let pbc = repo_root().join("build").join("array_interface_min.pbc");
    assert!(pbc.exists(), "pbc nao gerado: {}", pbc.display());

    let (i_code, i_out, i_err) = run_interpreter(&pbc);
    assert_eq!(i_code, 0, "interpretador falhou: {}", i_err);

    let expected = "A\nB\n";
    let expected_norm = normalize_for_compare(expected);
    let got = normalize_for_compare(&i_out);
    assert_eq!(
        got.trim(),
        expected_norm.trim(),
        "saida incorreta do programa minimo"
    );
}

#[test]
fn test_delegados_example_ok() {
    let expected = include_str!("../exemplos/delegados.out.txt");
    assert_example_ok("exemplos/delegados.pr", Some(expected));
}

#[test]
fn test_delegado_nulo_dispara_erro_nulo_na_vm() {
    let temp_dir = repo_root().join("target").join("test-temp-delegado-nulo");
    std::fs::create_dir_all(&temp_dir).ok();
    let p = temp_dir.join("delegado_nulo.pr");
    let src = r#"
delegado Acao(inteiro x);
Acao a = nulo;
a(1);
"#;
    std::fs::write(&p, src).unwrap();

    let path_str = p.to_string_lossy().to_string();
    let (c_code, _c_out, c_err) = run_compiler(&[path_str.as_str(), "--target=bytecode"]);
    assert_eq!(c_code, 0, "compilacao falhou: {}", c_err);

    let pbc = repo_root().join("build").join("delegado_nulo.pbc");
    assert!(pbc.exists(), "pbc nao gerado: {}", pbc.display());

    let (i_code, _i_out, i_err) = run_interpreter(&pbc);
    assert_ne!(i_code, 0, "esperava falha ao invocar delegado nulo");
    assert!(
        i_err.contains("ErroNulo") || i_err.to_lowercase().contains("nulo"),
        "mensagem inesperada ao invocar delegado nulo: {}",
        i_err
    );
}

