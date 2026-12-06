# Questões coletivas: usar e contribuir

[Início](../README.md) · [Guia de uso](../docs/uso.md)

Importe questões compartilhadas no Test Craft ou crie questões no editor e proponha sua inclusão no catálogo.

- [Usar questões do catálogo](#usar-questões-do-catálogo)
- [Criar e compartilhar questões](#criar-e-compartilhar-questões)
- [Formato dos arquivos](#formato-dos-arquivos)

## Usar questões do catálogo


Abra **Banco de questões → Importar / exportar → Explorar banco comunitário**. A janela consulta a pasta `questoes/` da branch `main` do repositório `jorgewattes/test-craft`. Marque os **assuntos** ou **subtópicos** desejados: cada opção mostra o quantitativo de questões entre parênteses e inclui todas as questões do grupo. Marcar um assunto inclui todos os seus subtópicos. A busca filtra os nomes dos grupos; **Selecionar tópicos encontrados** marca os grupos encontrados. A seleção é mantida durante a busca, sem selecionar questões individualmente. Questões idênticas já no banco são ignoradas, inclusive se foram movidas de categoria; cada grupo informa quantas são novas. Questões editadas podem ser reconhecidas como novas.

Clique em **Conferir questões selecionadas**, ajuste as categorias de destino se desejar e confirme **Importar**. Só essa confirmação adiciona e salva a seleção no banco local SQLite; cancelar não altera suas questões. Os identificadores locais são gerados novamente para evitar colisões, e as questões existentes são preservadas. O limite local é de 10.000 questões.

**Atualizar do repositório** recarrega o catálogo publicado. Para consultar um fork, informe `conta/repositorio`; a consulta usa sempre a branch `main` e a pasta `questoes/`. Não exige login. O catálogo é carregado em memória para navegação; apenas as questões confirmadas entram no banco local. Nenhuma questão, prova ou lista de alunos é enviada ao GitHub. Uma falha de conexão mantém o catálogo anterior e exibe a mensagem para tentar novamente.

Sem internet, clique em **Usar cópia incluída**: cada compilação inclui uma cópia da pasta de questões daquele momento, que pode estar desatualizada. Também é possível baixar o repositório pelo GitHub (**Code → Download ZIP**), extrair e usar **Abrir pasta de questões…**, escolhendo a pasta `questoes` que contém `index.json`. Esse caminho permite conferir contribuições antes de abrir um PR.

## Baixar sem usar o navegador do aplicativo

Acesse [a pasta de questões no GitHub](https://github.com/jorgewattes/test-craft/tree/main/questoes). Abra um JSON e use **Download raw file** para salvá-lo; em seguida use **Importar / exportar → Importar arquivos JSON / Moodle XML** no Test Craft. Um arquivo pode conter várias questões, organizadas na mesma categoria. A importação comum de arquivos adiciona todo o conteúdo confirmado; use o banco comunitário para selecionar por assunto ou subtópico e evitar cópias idênticas.

## Criar e compartilhar questões

O catálogo inclui seis exemplos autorais de Eletricidade CC e 50 questões compartilhadas pelo mantenedor. Os nomes das pastas usam minúsculas, sem acentos e com hífens; os nomes exibidos no software vêm do campo `category` de cada questão:

```text
questoes/
  index.json
  README.md
  eletricidade-cc/
    lei-de-ohm/questoes.json
    resistores-equivalentes/questoes.json
    potencia-eletrica/questoes.json
```

Use **Assunto/Subtópico** em `category`, por exemplo `Eletricidade CC/Lei de Ohm`. Barras adicionais criam níveis mais específicos. A dificuldade (`Example`, `Easy`, `Medium`, `Hard`, `Challenge`) é independente da categoria e é opcional.

1. No GitHub, faça uma cópia do projeto na sua conta (**Fork**) e crie uma branch para a contribuição.
2. No aplicativo, crie e valide as questões. Exporte a seleção em **JSON**, que preserva fórmulas, variáveis e imagens incorporadas. Marque as questões como **Prontas**, confira o gabarito e use conteúdo de sua autoria ou que você tenha direito de distribuir sob a licença MIT do projeto. Informe autoria e origem no PR.
3. Salve o arquivo em `questoes/<assunto>/<subtopico>/<nome>.json`. Use os arquivos existentes como modelo. Os IDs precisam ser únicos dentro de cada arquivo; podem se repetir em arquivos diferentes.
4. Se criou um arquivo novo, adicione o caminho relativo à lista `files` em `questoes/index.json`. Sem essa entrada ele não aparecerá no navegador. Para aumentar um arquivo existente, acrescente itens em `questions`; não remova nem renumere os itens antigos sem necessidade.
5. Use **Abrir pasta de questões…** para testar a pasta do seu fork, navegar, visualizar e importar somente a seleção desejada. Confira a categoria e gere uma prévia de prova.
6. Se estiver com o ambiente de desenvolvimento instalado, execute `cargo test --locked` e `cargo build --release --locked`. O teste do catálogo confere os arquivos incluídos, as categorias e a validação das questões.
7. No GitHub, abra um **Pull Request** (pedido para incluir sua contribuição no projeto) descrevendo o assunto, os subtópicos, a quantidade adicionada, a autoria/origem e a conferência dos gabaritos. Depois do merge em `main`, **Atualizar do repositório** disponibiliza as novas questões sem reinstalar o aplicativo. A cópia sem internet é renovada na próxima compilação.

## Formato dos arquivos

O índice tem este formato (acrescente novos caminhos, preservando os atuais):

```json
{
  "version": 1,
  "files": [
    "eletricidade-cc/lei-de-ohm/questoes.json",
    "eletricidade-cc/resistores-equivalentes/questoes.json",
    "eletricidade-cc/potencia-eletrica/questoes.json"
  ]
}
```

Exemplo mínimo de arquivo de questões:

```json
{
  "version": 1,
  "questions": [{
    "id": 1,
    "title": "Corrente em um resistor",
    "category": "Eletricidade CC/Lei de Ohm",
    "status": "Ready",
    "difficulty": "Easy",
    "text": "Um resistor de 6 Ω recebe 12 V. Qual é a corrente?",
    "variables": [],
    "answers": [
      { "text": "2 A", "correct": true },
      { "text": "0,5 A", "correct": false }
    ]
  }]
}
```

O catálogo aceita JSON versão 1, até 100 arquivos, 2 MB por arquivo e 20 MB no total, com até 10.000 questões distintas. Caminhos devem ter ao menos assunto/subtópico/arquivo, sem espaços, acentos, barras invertidas ou `..`. Não use links para imagens externas: exporte as imagens incorporadas pelo aplicativo. Arquivos ausentes, JSON incompatível ou rascunhos impedem o carregamento e geram uma mensagem com o arquivo responsável; o banco local permanece intacto. Questões com problemas nas fórmulas ou alternativas aparecem com a marca **Revisar alternativas / valores** e são excluídas da importação por padrão; podem ser incluídas explicitamente para corrigir no editor. Contribuições são tratadas apenas como dados, sem executar scripts ou código.


## Autoria e origem do catálogo

Antes de contribuir, confira autoria, permissão de distribuição, enunciados, fórmulas e gabaritos. Não inclua bancos locais, nomes de alunos, provas ou credenciais. A licença [MIT](../LICENSE) aplica-se ao software e aos exemplos autorais. As referências existentes nos títulos e no XML de origem foram preservadas.

Os oito arquivos `banco-local.json` foram exportados em 6 de dezembro de 2026 do banco de 50 questões exibido no aplicativo. Contêm os enunciados, as variáveis, as alternativas e 18 imagens incorporadas. Somente as categorias receberam o prefixo `Eletricidade CC/` para a navegação por assunto e subtópico; o banco local não foi alterado. O catálogo total contém **56 questões**.
