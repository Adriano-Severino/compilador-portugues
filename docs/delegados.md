# Delegados (`delegado`) — Linguagem Pôr do Sol

Delegados definem tipos funcionais com verificação estática de assinatura, permitindo armazenar referências para funções livres, métodos de instância (preservando o receptor `este`) ou métodos estáticos e invocá-los de forma indireta.

## Sintaxe de declaração

Um tipo delegado é declarado no nível global ou dentro de um `espaco`, podendo omitir o tipo de retorno (equivalente a `vazio`) ou informar o tipo de retorno explicitamente:

```portugues
// Retorno vazio implícito
delegado Manipulador(inteiro x);

// Com modificador de visibilidade e retorno explícito
publico delegado inteiro Transformador(inteiro x);
publico delegado texto Formatador(texto nome, inteiro repeticoes);
```

Parâmetros genéricos também são aceitos na assinatura da declaração:

```portugues
delegado TRetorno Conversor<TEntrada, TRetorno>(TEntrada item);
```

## Criação e conversão implícita de métodos

Um valor de delegado pode ser obtido por **conversão implícita** de função/método (grupo de métodos) em locais com tipo esperado conhecido (declaração de variável, atribuição, campo, retorno ou argumento de função/método/construtor) ou por **construção explícita** com `novo`:

```portugues
classe Calculadora {
    publico inteiro Base { obter; definir; }

    publico Calculadora(inteiro b) {
        este.Base = b;
    }

    publico inteiro SomarBase(inteiro x) {
        retorne este.Base + x;
    }

    publico estática inteiro Dobrar(inteiro x) {
        retorne x * 2;
    }
}

função vazio Imprimir(inteiro x) {
    imprima(x);
}

Manipulador d1 = Imprimir;
Manipulador d2 = novo Manipulador(Imprimir);

Calculadora calc = novo Calculadora(10);
Transformador d3 = calc.SomarBase;       // captura a instância `calc`
Transformador d4 = Calculadora.Dobrar;   // método estático
```

O verificador de tipos valida:
- Existência do tipo delegado no escopo/namespace;
- Compatibilidade exata da aridade e dos tipos dos parâmetros;
- Compatibilidade do tipo de retorno entre o método/função e o delegado;
- Valor `nulo` é atribuível a variáveis e campos do tipo delegado.

## Invocação indireta

Delegados podem ser chamados diretamente como funções, via `.Invocar(...)`, a partir de campos/propriedades de objetos ou em expressões encadeadas:

```portugues
d1(42);
d2.Invocar(99);

inteiro r1 = d3(8);          // 18
inteiro r2 = d4.Invocar(15); // 30

// Encadeamento em expressão que retorna um delegado
Transformador op = ObterOperacao();
inteiro r3 = op(5);
inteiro r4 = (ObterOperacao())(5);
```

No interpretador de bytecode (`.pbc`), invocar um delegado com valor `nulo` dispara `Sistema.Erros.ErroNulo` em tempo de execução.

## Status nos backends

| Backend | Suporte atual |
|---|---|
| `bytecode` + `interpretador` | Completo (funções livres, métodos de instância, estáticos, campos/propriedades, `.Invocar`, chamada encadeada e `ErroNulo` em alvo nulo). |
| `llvm-ir` | Tipo representado como fat pointer `{ i8*, i8* }` para compatibilidade estrutural; despacho completo previsto nas etapas seguintes de A.4. |
| `cil` | Mapeamento de assinatura base (`object`) para compatibilidade; geração de `MulticastDelegate` prevista nas etapas seguintes de A.4. |
