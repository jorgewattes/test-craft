# Desenvolvimento

[Voltar ao início](../README.md)

### Conectar o Codex ao GitHub

Abra **configurar-github.cmd** nesta pasta e conclua a autorização no navegador oficial do GitHub com uma conta que possa atualizar [jorgewattes/test-craft](https://github.com/jorgewattes/test-craft). Requer Git e GitHub CLI (`gh`) instalados. Depois, peça ao Codex para enviar as atualizações. O atalho verifica a permissão de escrita, configura o Git somente para este projeto e preenche a identidade de commits ausente com a conta conectada. Nenhuma atualização é publicada durante a configuração.

Para conferir a conexão sem abrir o login:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/setup-github.ps1 -CheckOnly
```

Se aparecer `detected dubious ownership`, abra novamente **configurar-github.cmd** atualizado. O atalho autoriza somente a pasta deste projeto durante os comandos de configuração, sem alterar a confiança global do Git.

Se o login expirar, abra novamente o atalho. Não envie senhas ou tokens pelo chat. As instruções para próximas sessões do Codex estão em **AGENTS.md**. Consulte também a [documentação oficial do Codex](https://developers.openai.com/codex/).

No Craft Anything, o perfil **Codex Caderno GitHub** usa o executor do Craft (`build_command_run`) com seu usuário habitual do Windows. Se o terminal isolado informar **CodexSandboxOffline**, o Codex deve repetir a verificação por esse executor antes de solicitar um novo login. Se o executor estiver indisponível, abra o Codex ou o PowerShell com seu usuário habitual do Windows.

O código fica na pasta **app/** do projeto, branch **main**, no repositório **jorgewattes/test-craft**. A versão atual é **0.4.11**, distribuída em MSI, ZIP e SHA-256. A confirmação da última publicação verificada e da integridade dos downloads fica em **release-verification.json**. A publicação por tag gera os pacotes no GitHub Actions; só está concluída quando o workflow terminar e os quatro arquivos estiverem disponíveis na Release. A validação ICE do MSI é obrigatória no workflow.

Com Rust e Visual Studio Build Tools instalados:

```powershell
cargo test --locked
cargo build --locked
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-release.ps1
```

O script gera MSI, ZIP, SHA-256, relatório de assinatura e as notas da versão em **dist/**. A configuração `unsignedReleaseVersion: "0.4.11"` em **release-config.json** mantém a distribuição sem certificado nesta versão, inclusive no GitHub Actions. Outras versões exigem assinatura por padrão; a preparação local sem certificado precisa de `-AllowUnsigned`. Configure a assinatura conforme [SIGNING.md](../SIGNING.md). Tags `vX.Y.Z` correspondentes à versão do Cargo.toml publicam os pacotes com as notas da versão atual e validação ICE obrigatória do instalador.

Imagens usam buffers imutáveis compartilhados (`Arc<[u8]>`) em memória, preservando a representação JSON como lista de bytes. A prévia mantém somente um resultado e recalcula quando questão, identificador do sorteio ou exemplo de validação mudam. A leitura SQLite desserializa diretamente do buffer da linha; gravações continuam atômicas e verificam a revisão antes de aceitar inclusive operações sem alteração.

O servidor MCP é compilado junto com o aplicativo em **test-craft-mcp.exe**, reutilizando a biblioteca de geração, armazenamento e PDF. Veja [conexão, ferramentas e testes do MCP](../MCP.md). O transporte real é testado com `python scripts/test-mcp.py --exe target/debug/test-craft-mcp.exe`; execute esse teste com seu usuário habitual do Windows.
