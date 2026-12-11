# Conectar um agente ao Test Craft

O **Test Craft MCP** permite que um agente consulte seu banco, elabore questões calculadas, prepare provas conforme suas orientações, confira versões e gere os PDFs com o mesmo motor do aplicativo. O executável `test-craft-mcp.exe` acompanha o MSI e o ZIP; não precisa instalar Python, Node ou um modelo de IA no programa.

## Conectar sem programar

1. Instale a [versão atual do Test Craft](https://github.com/jorgewattes/test-craft/releases/latest). Na versão portátil, extraia **todo o ZIP**, incluindo os dois executáveis. Ao migrar de uma versão portátil anterior a 0.4.11, baixe o ZIP completo para obter o novo servidor MCP.
2. No programa, abra **Sobre e atualizações → Conectar um agente por MCP → Copiar configuração MCP**.
3. No seu cliente de agentes, adicione um **servidor MCP local por stdio** e cole a configuração. Se o cliente pedir campos separados, use `command` e `args` do objeto `test-craft`.
4. Habilite as ferramentas do servidor e forneça suas orientações ao agente. O cliente inicia o servidor automaticamente quando conecta.

É necessário um cliente capaz de iniciar executáveis locais por **stdio**. Este servidor não oferece um endereço HTTP público e não conecta automaticamente contas de IA. A configuração copiada já inclui os caminhos da instalação e da pasta de dados usada pelo programa; funciona mesmo quando esses caminhos contêm espaços. Os resultados consultados entram no contexto do agente escolhido por você.

Exemplo de pedido:

> Elabore uma prova de eletricidade para estes alunos: [cole os nomes]. Use cinco questões de Lei de Ohm, nível Fácil, com os mesmos enunciados e a mesma ordem de alternativas para a turma, mas valores individuais. Use o cabeçalho que informei. Confira cálculos e gabarito antes de exportar. Se não houver questões suficientes no banco, informe e proponha questões novas.

O agente deve buscar as categorias existentes e pedir apenas informações necessárias que estejam faltando. O prompt MCP **elaborar_prova**, com o argumento **orientacoes**, já fornece esse fluxo. O servidor executa operações determinísticas; quem interpreta a linguagem natural é o agente conectado.

## O que o agente pode fazer

| Ferramenta | Finalidade |
| --- | --- |
| `bank_status` | Conferir conexão, revisão, limites e pastas. |
| `category_list` | Consultar categorias exatas com contagens diretas, sem descendentes. |
| `question_search` | Buscar por texto, categoria, dificuldade e situação; obter resumos paginados. |
| `question_get` | Conferir uma questão, fórmulas, alternativas e metadados de imagens. |
| `question_validate` | Validar uma questão nova sem gravá-la no banco. |
| `exam_prepare` | Montar uma prévia usando quotas, IDs e/ou questões novas. |
| `exam_preview` | Conferir uma versão por aluno, com gabarito opcional. |
| `exam_reorder` | Reordenar as questões de todas as versões antes de exportar. |
| `exam_export` | Gerar PDFs da prévia exata, sem novo sorteio. |
| `exam_discard` | Liberar a prévia em memória sem apagar arquivos exportados. |

O banco de questões é **somente leitura**: o servidor não cria, migra, apaga ou altera o SQLite. Questões novas ficam na prova preparada, sem serem incorporadas ao banco. Imagens existentes no banco são preservadas na geração; a consulta retorna seus metadados, evitando transmitir os bytes a cada chamada. Questões novas aceitam texto, alternativas e variáveis; a inclusão de imagens novas continua disponível no editor do aplicativo.

Desconecte o cliente MCP antes de atualizar o programa para liberar o executável do servidor. As prévias em memória deixam de existir ao reiniciar; os arquivos já exportados permanecem disponíveis.

`exam_prepare` não grava arquivos. A gravação ocorre em `exam_export`, dentro da pasta de saída configurada; com o banco real, o lote também entra no histórico do programa. Abra **Arquivos locais → Atualizar** para conferir a prévia. PDFs e provas antigas permanecem intactos. Para gerar novamente questões autorais que não estão no banco, envie sua especificação ao MCP novamente.

## Seleção e prévia

- Use **pools OU question_ids** para selecionar do banco. `questions` pode acrescentar questões autorais aos dois formatos, inclusive na mesma categoria, sem substituir as selecionadas.
- Cada quota usa uma **categoria exata**, como `Eletricidade CC/Lei de Ohm`. Consulte `category_list`: as contagens não somam descendentes. `ready_before_validation` é a quantidade marcada como Pronta, antes de verificar cálculos; use `question_search` com `status: "ready"` para conferir elegibilidade.
- Em quotas, `difficulty` aceita `all`, `unclassified`, `Example`, `Easy`, `Medium`, `Hard` e `Challenge`; omitido, inclui todos os níveis. Os níveis correspondem a Exemplo, Fácil, Média, Difícil e Desafio. IDs são **strings decimais**, para preservar identificadores grandes.
- `same_questions: true` mantém as mesmas questões e as alternativas embaralhadas uma vez para a turma, com valores individuais e gabarito comum. `false` sorteia por aluno. Letras podem se repetir aleatoriamente; não há posição A fixa.
- Uma mesma especificação e revisão reaproveitam a prévia existente. Use a `seed` para reproduzir o sorteio nesta versão do programa.
- Depois de preparar, use o `draft_id` retornado em todas as chamadas. `exam_preview` recebe `student_index`, `offset`, `limit` e `include_key`. Índices começam em **0**; o gabarito é omitido se `include_key` não for `true`.
- `exam_reorder` recebe uma permutação completa dos índices da **prévia atual**. A mesma ordem é aplicada a todos os alunos, com valores, alternativas e gabaritos acompanhando a questão. Uma prévia exportada não é reordenada; prepare outra para alterar o conteúdo.
- `exam_export` reutiliza exatamente a prévia e, em repetições, os mesmos arquivos. Se falhar apenas ao gravar o histórico, repetir a chamada tenta gravá-lo novamente, sem criar outra prova.

## Exemplo de questão autoral

Envie este objeto a `question_validate`; depois use-o no array `questions` de `exam_prepare`:

```json
{
  "title": "Tensão em um resistor",
  "category": "Eletricidade/Lei de Ohm",
  "difficulty": "Easy",
  "text": "Um resistor de {r} ohms conduz {i} A. Qual é a tensão?",
  "variables": [
    {"name": "r", "min": 10, "max": 100, "decimals": 0},
    {"name": "i", "min": 1, "max": 5, "decimals": 0}
  ],
  "answers": [
    {"text": "{={r}*{i}} V", "correct": true},
    {"text": "{={r}*{i}+5} V", "correct": false},
    {"text": "{={r}*{i}-5} V", "correct": false}
  ]
}
```

Uma solicitação de preparação usando o banco pode ser:

```json
{
  "title": "Avaliação de Física",
  "institution": "Escola exemplo",
  "teacher": "Professor(a)",
  "class_name": "Turma A",
  "date": "11/12/2026",
  "students": ["Aluno exemplo 1", "Aluno exemplo 2"],
  "seed": 2026,
  "same_questions": true,
  "pools": [{"category": "Eletricidade CC/Lei de Ohm", "count": 3, "difficulty": "Easy"}]
}
```

Os nomes e a categoria acima são exemplos: o agente deve usar a turma e o banco reais informados pelo professor. Ausência de questões suficientes, erros de cálculo ou seleções sobrepostas retornam um erro explicado, sem diminuir as quantidades silenciosamente.

## Limites e desempenho

O servidor mantém uma conexão de leitura e consulta a revisão do SQLite antes de recarregar o banco. O índice textual é montado somente quando a revisão muda; validações feitas nas consultas são reaproveitadas nessa revisão. As consultas retornam até **50 itens** por página, com **10** por padrão; não retornam XML original nem bytes de imagens. Datasets exibem somente os primeiros 20 valores na consulta; o motor usa o conjunto completo na geração.

Há até **quatro prévias**, válidas por **30 minutos desde a criação**, neste processo. Reiniciar ou desconectar o servidor perde essas prévias, preservando PDFs e históricos já exportados. Cada lote aceita 1–100 questões por aluno, até 1.000 alunos e no máximo 10.000 instâncias. Uma mensagem de entrada tem até 4 MiB; entradas maiores retornam erro e encerram a conexão. Questões novas têm até 12 variáveis, 2–8 alternativas, 10.000 valores por variável, 20.000 bytes de enunciado, 10.000 por alternativa, 500 de título e 100 de categoria. Cabeçalhos têm até 1.000 bytes por campo e nomes até 200 bytes, sem caracteres de controle.

As ferramentas são processadas em sequência. Não existe execução de comandos arbitrários, acesso a URLs ou escolha de caminhos por argumentos das ferramentas. A pasta de dados e o destino de exportação são escolhidos na configuração de inicialização.

## Uso técnico e configuração manual

```powershell
cargo build --release --locked
target\release\test-craft-mcp.exe --demo --print-config
target\release\test-craft-mcp.exe --data-dir "D:\Meus dados\Test Craft\data" --output-dir "D:\Provas"
```

`--demo` utiliza somente exemplos em memória. Com dados reais, o arquivo `banco.sqlite3` deve existir na pasta indicada; abra ou importe seu banco no aplicativo primeiro. Sem `--data-dir`, ambos os executáveis usam a mesma regra: dados da instalação em `%LOCALAPPDATA%\Test Craft\data`, ou pasta `data` ao lado da versão portátil. `--print-config` apenas imprime JSON e termina, sem abrir ou alterar o banco. Consulte também [mcp-client.example.json](mcp-client.example.json).

O transporte é JSON-RPC 2.0 por stdio: um objeto JSON UTF-8 por linha, somente mensagens MCP em stdout e diagnósticos em stderr. Suporta MCP **2026-07-28** por metadados em cada pedido (`server/discover`, `resultType`, identidade da resposta), e os clientes com handshake `initialize`/`notifications/initialized` nas versões **2025-11-25**, **2025-06-18**, **2025-03-26** e **2024-11-05**. Um cliente legado pode negociar uma das versões suportadas. Fechar stdin encerra o processo; o cliente pode terminá-lo caso uma operação em curso exceda seu tempo de espera.

Fontes do protocolo: [stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio), [versionamento](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning) e [ferramentas](https://modelcontextprotocol.io/specification/2026-07-28/server/tools). Os schemas públicos ficam em [mcp/tools.json](https://github.com/jorgewattes/test-craft/blob/main/mcp/tools.json), e o guia do agente em [mcp/orientacoes.txt](https://github.com/jorgewattes/test-craft/blob/main/mcp/orientacoes.txt).

## Verificar a integração

```powershell
cargo test --locked
cargo build --locked
python scripts/test-mcp.py --exe target/debug/test-craft-mcp.exe
```

O teste de processo usa somente exemplos e pastas temporárias em `checks/`, sem abrir o banco pessoal. Confere descoberta, handshake, schemas, criação de questões, prévia, gabarito, exportação, repetição idempotente e encerramento por EOF. Os testes Rust também verificam atualização de revisão do SQLite, histórico compartilhado com o aplicativo, limites, expiração e preservação do banco.
