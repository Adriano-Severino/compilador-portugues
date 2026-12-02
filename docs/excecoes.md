# Exceções (`tente` / `capture` / `finalmente` / `falhe`)

> **Status:** implementado nos backends bytecode/interpretador (A.3.2–A.3.5), LLVM IR (A.3.6) e CIL/.NET (A.3.7) — `tente`/`capture`/`finalmente`/`falhe` compilam para `.pbc`, para binário nativo via `invoke`/`landingpad` + ABI `__cxa_*` (libc++abi/libunwind) e para regiões `.try`/`.catch`/`.finally` do ILASM executáveis no runtime .NET, com captura por tipo, filtro `quando`, `finally` em todos os caminhos (inclusive `retorne`) e propagação entre funções. Console e `.pbl` ainda rejeitam programas com exceções. A hierarquia `Sistema.Erros` da stdlib está implementada em A.3.8: nativos de I/O (`Arquivo`, `Diretorio`, `Leitor`) lançam `ErroIo` e `Json.Desserializar` lança `ErroFormato` em falhas reais, capturáveis nos três backends (ver `exemplos/excecoes_stdlib.pr`).

Por do Sol adota um modelo de exceções inspirado em C#: exceções são objetos de classes que herdam de `Sistema.Erros.Erro`, podem ser lançadas com `falhe`, capturadas por tipo com `capture` e sempre têm um bloco `finalmente` executado em todos os caminhos.

## Sintaxe básica

```pordosol
usando Sistema.Erros;

tente {
    inteiro numero = inteiro.Parse("abc");
    imprima(numero);
} capture (ErroNumero e) {
    imprima("Falha ao converter: " + e.Mensagem);
} finalmente {
    imprima("Fim da operação");
}
```

## `tente` — bloco protegido

`tente { ... }` delimita o código que pode lançar exceções. Deve ser seguido de **pelo menos um** `capture` ou `finalmente`.

## `capture` — captura por tipo

`capture (TipoExcecao nome)` captura exceções do tipo declarado **ou de tipos derivados** (mesma semântica de `catch` do C#). Múltiplos `capture` são avaliados em ordem:

```pordosol
capture (ErroIo e) {
    imprima("Erro de I/O: " + e.Mensagem);
} capture (Erro e) {
    imprima("Erro genérico: " + e.Mensagem);
}
```

- **Ordem obrigatória:** do tipo mais específico para o mais geral. `capture (Erro e)` antes de `capture (ErroIo e)` é erro de compilação (o segundo seria inalcançável).
- **Sem tipo:** `capture ()` captura qualquer exceção, sem binding (para relançar com `falhe`, declare o tipo base: `capture (Erro e)` com `usando Sistema.Erros`).
- **Sem binding:** `capture (ErroIo)` captura por tipo sem nomear a exceção, útil quando só interessa o tipo.

### Filtro opcional

`capture ... quando (condicao)` adiciona um filtro à captura (equivalente ao `when` do C#):

```pordosol
capture (ErroIo e) quando (e.Codigo == 2) {
    imprima("Arquivo não encontrado");
}
```

## `finalmente` — limpeza garantida

`finalmente { ... }` executa **sempre**, em todos os caminhos:

- após o bloco `tente` terminar normalmente;
- após um `capture` executar;
- quando uma exceção **não capturada** propaga para fora;
- quando `retorne` é executado dentro de `tente` ou `capture` (o `finalmente` roda antes do retorno efetivo).

```pordosol
função inteiro LerArquivo(texto caminho) {
    Arquivo arquivo = Arquivo.Abrir(caminho);
    tente {
        retorne arquivo.LerTudo();
    } capture (ErroIo e) {
        retorne -1;
    } finalmente {
        arquivo.Fechar();   // executa mesmo com retorne
    }
}
```

## `falhe` — lançamento

`falhe` lança uma exceção. Duas formas:

```pordosol
falhe "mensagem";                       // atalho: falhe novo Erro("mensagem")
falhe novo ErroIo("falha ao abrir", 2); // lança uma instância explícita
falhe e;                                // relança a exceção capturada `e`
```

- `falhe "texto"` cria e lança `Sistema.Erros.Erro` com a mensagem.
- `falhe expressao` lança a instância produzida pela expressão; o tipo deve ser `Erro` ou derivado.
- `falhe e;` dentro de um `capture` que nomeia `e` relança a exceção capturada (equivalente a `throw;` do C#, preservando a pilha original). `falhe;` sem expressão relança a exceção em captura dentro de um `capture`/`tente` aninhado.

## Exceção não capturada

Se nenhuma `capture` corresponde ao tipo lançado, a exceção propaga para o chamador. No nível do programa, a exceção não tratada encerra a execução com mensagem de erro e pilha de chamadas:

```
erro: ErroIo: falha ao abrir
  em LerArquivo (arquivo.pr:12)
  em Principal (arquivo.pr:30)
```

## Hierarquia de exceções (`Sistema.Erros`)

Exceções são classes normais. Toda exceção herda de `Sistema.Erros.Erro`, que expõe:

| Membro | Tipo | Descrição |
|---|---|---|
| `Mensagem` | `texto` | Mensagem descritiva do erro |
| `Pilha` | `texto` | Pilha de chamadas no momento do lançamento |

Hierarquia implementada em `sistema-padrao/src/sistema/erros/erros.pr` (A.3.8):

```
Sistema.Erros.Erro            — erro genérico (base de todas)
├── ErroArgumento             — argumento inválido
├── ErroIndice                — índice fora dos limites
├── ErroNulo                  — acesso a membro de referência nula
├── ErroOperacao              — operação inválida (divisão por zero etc.)
├── ErroIo                    — falhas de entrada/saída (arquivo, rede)
├── ErroFormato               — falha de parsing/conversão (JSON, número)
└── ErroEstado                — estado inválido do objeto
```

## Regras e restrições

- `tente` exige ao menos um `capture` ou `finalmente`.
- `capture`/`finalmente` só aparecem como parte de um `tente`; não são válidos isoladamente.
- O tipo do `capture` deve ser `Erro` ou tipo derivado; capturar tipo não relacionado é erro de compilação.
- O binding do `capture` (ex.: `e`) tem o tipo declarado e só existe dentro do bloco.
- Exceções não são valores de primeira classe: não podem ser armazenadas em variáveis fora de `capture`, passadas como argumento ou retornadas (só relançadas com `falhe`).
- `falhe` só aceita `Erro` ou derivado; `falhe 42` é erro de compilação.
- `retorne` dentro de `capture`/`tente` executa `finalmente` antes de efetivamente retornar (semântica C#).

## Notas de implementação (design, não especificação de backend)

Referências para as tarefas seguintes:

- **A.3.2 (lexer/parser/AST) — implementado:** tokens `tente`, `capture`, `finalmente`, `falhe`, `quando`; AST `Comando::Tente { bloco, captures, bloco_finalmente }` e `Comando::Falhe(Option<Expressao>)`, com `CaptureExcecao { tipo, nome, filtro, corpo }`. Relançamento usa `falhe e;`/`falhe;` (não foi criada keyword `lance`).
- **A.3.3 (type checker):** validar ordem dos captures (tipo mais específico primeiro), tipo do binding, tipo do argumento de `falhe`, e resolução de `Sistema.Erros.*`.
- **A.3.4 (runtime):** exceção carrega tipo, mensagem, pilha de chamadas e referência de causa; `finally` executa em todos os caminhos incluindo retorno e exceção não capturada.
- **A.3.5 (bytecode):** opcodes de throw/catch ou tabela de handlers no `.pbc`; interpretador mantém pilha de exceção em modo debug.
- **A.3.6 (LLVM) — implementado:** `invoke`/`landingpad`/`resume` com personality `__gxx_personality_seh0`; todas as exceções compartilham um único typeinfo (`@.porsol_tinfo`) e o dispatch por classe é feito no codegen comparando o ponteiro do vtable do objeto com os subtipos conhecidos. `retorne` dentro de `tente` usa valor de retorno pendente (`%eh.ret`); propagação entre `tente` aninhados usa `__cxa_rethrow` via helper `@porsol_rethrow` (`porsol_eh.c`). O link de programas com EH usa clang llvm-mingw com `-lc++abi -lunwind -lc++` (requer essas DLLs no PATH em Windows).
- **A.3.7 (CIL) — implementado:** cada `tente` emite um `catch` único de `[System.Runtime]System.Exception` com dispatch manual por `isinst`/`brfalse` para cada `capture` (preserva ordem, subtipos e filtro `quando`; exceção sem capture correspondente é relançada com `throw`). Classes-raiz de erro estendem `System.Exception` e seu `base(...)` é mapeado para os construtores de `System.Exception`. Como `ret` é inválido dentro de regiões protegidas, `retorne` em `tente`/`capture` guarda o valor num local pendente e sai com `leave` para um epílogo do método (equivalente ao `%eh.ret` do LLVM). Quando há `capture` + `finally`, o `finally` é emitido como região `.try` externa aninhada — a forma `.try{}catch{}finally{}` do ilasm não estende a proteção do `finally` sobre os handlers `catch` e gera `InvalidProgramException`.
- **A.3.8 (`Sistema.Erros` na stdlib) — implementado:** `sistema-padrao/src/sistema/erros/erros.pr` define `Erro` (`Mensagem`, `Pilha`) e os derivados `ErroArgumento`, `ErroIndice`, `ErroNulo`, `ErroOperacao`, `ErroIo` (+`Codigo`), `ErroFormato`, `ErroEstado`. No bytecode, os nativos retornam `EXC|<fqn>|<mensagem>` e a VM instancia a exceção correspondente; no CIL, as classes `Sistema.Erros.*` são mapeadas para a hierarquia `System.*` da BCL (`Erro`→`System.Exception`, `ErroIo.Codigo`↔`HResult`); no LLVM, os objetos são `PorsolObj` do runtime C — nativos que falham registram uma exceção pendente (`porsol_raise_erro`) consumida após cada chamada nativa dentro de `tente` (`porsol_take_exc` + `__cxa_throw`), o teste de tipo usa `porsol_obj_is_a` por FQN e o objeto é copiado para storage de `__cxa_allocate_exception` antes do lançamento. `exemplos/excecoes_stdlib.pr` cobre captura por subtipo e por classe base nos três backends.
- **A.7 (async):** `assíncrona`/`aguarde` deve propagar exceções através de `Tarefa<T>`; exceção dentro de task é re-lançada no `aguarde`.
