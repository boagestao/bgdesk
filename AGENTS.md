# Instruções para agentes

## Versão do aplicativo

- A base do BGDesk acompanha o RustDesk upstream: atualmente **1.5.3**. Por instrução explícita do usuário, revisões funcionais BGDesk usam sufixo numérico: `1.5.3-1` a `1.5.3-9`, sem mudar a base. A revisão atual é **1.5.3-9** (mostra no card do suporte uma miniatura do wallpaper do cliente, enviada em segundo plano depois que a sessão começa, e ícones próprios para iPhone e para telas compartilhadas pelo navegador). A 1.5.3-8 corrigiu timeout, reconhecimento do placeholder e repetição da cópia de arquivos pelo clipboard no macOS. A 1.5.3-7 fez os seguintes ajustes: o cliente Windows volta a desenhar com Skia, pois o Impeller deixava a janela branca em computadores antigos; o suporte mantém o Impeller; e o campo de ID não seleciona mais o texto durante a digitação. A 1.5.3-6 fez o Desconectar do host impedir a reconexão automática do técnico; o host espera a mensagem chegar e recusa a retomada daquela sessão. A 1.5.3-5 fez a janela inicial do cliente crescer quando o aviso de atualização aparece, deixando o botão Atualizar visível. A 1.5.3-4 fez o Windows voltar a abrir a janela principal quando outro programa tem uma janela oculta com o título "BGDesk". A 1.5.3-3 trouxe a reconexão após queda de rede sem novo aceite e o Cancelar que volta primeiro para Início. A 1.5.3-2 só recompilou as plataformas com os retries de rede do CI. A base anterior 1.5.1 teve as revisões 1.5.1-1 a 1.5.1-3.
- Não incremente a versão apenas para empacotamento, inclusão de plataformas ou nova tentativa de publicação. Mudanças funcionais podem incrementar a revisão numérica autorizada; a base só muda ao sincronizar o RustDesk, ou por instrução explícita do usuário.
- Mantenha `Cargo.toml`, `flutter/pubspec.yaml`, `libs/portable/Cargo.toml` e os respectivos `Cargo.lock` coerentes. O estado atual do Flutter é `1.5.3-9+80`.
- Sempre que a versão do aplicativo mudar, ajuste **tudo** que o build e o preflight leem ou conferem nessa revisão, no mesmo commit. Não deixe um manifesto novo com testes, empacotadores ou docs de estado atual ainda na revisão anterior. O `release.yml` falha em "Validate release tools" se isso ficar para trás.
- No bump: `Cargo.toml`, `Cargo.lock`, `libs/portable/Cargo.toml`, `libs/portable/Cargo.lock`, `flutter/pubspec.yaml` (revisão e `+N` do build), este `AGENTS.md` e `UPSTREAM.md`. Incremente o identificador de build do Flutter junto com a revisão (`+77` → `+78`).
- Procure a revisão anterior no repositório e atualize asserts, scripts e textos que descrevem a versão **atual**. Fixtures que usam uma revisão antiga de propósito (exemplo de comparador, tag histórica) permanecem. Prefira ler `Cargo.toml` em vez de literal, quando o teste deve acompanhar a revisão vigente.
- Antes de considerar o bump completo, rode o mesmo preflight do CI: `python -m unittest discover -s res/update -p 'test_*metadata*.py'`, `python -m unittest discover -s res/update -p 'test_website_release.py'`, `python -m unittest discover -s scripts/ci -p 'test_*.py'` e `bash scripts/check-linux-build-paths.sh`.
- Diferencie versão do aplicativo de identificação de build/publicação (commit, run e tentativa). Não use uma versão fictícia do aplicativo para resolver colisões de artefatos. Não sobrescreva silenciosamente releases ou metadados assinados existentes com bytes diferentes.

## Reaproveitamento de builds

- Por pedido explícito do usuário, a decisão de reutilizar uma build aprovada é pela **versão do aplicativo e alvo (plataforma/arquitetura)**, sem invalidar por diferenças de commit ou arquivos. Mudanças funcionais devem incrementar a revisão BGDesk; compare a versão completa, incluindo sufixo, para reaproveitamento.
- Exija job completo aprovado no `release.yml` da main deste repositório, todas as edições distribuídas no alvo e artefatos Actions não expirados (Windows x86: somente cliente; demais alvos: cliente e suporte). Antes de decidir pular a compilação, baixe e valide os arquivos reais de cada edição exigida: versão, seletores, hashes e tamanhos. No Windows, cada edição exigida precisa conter um Setup Inno; o nome do artefato ou um EXE do app não basta.
- Registre e preserve o commit/run de origem dos binários reaproveitados. Um erro apenas no empacotamento/CI não exige reconstruir os outros alvos aprovados da mesma versão.

## Workflows e publicação

- Enquanto qualquer execução enviada estiver ativa ou pendente, somente consulte status e logs resumidos; não edite, faça commit/push, cancele, instale o aplicativo nem dispare outra execução. Espere o workflow inteiro encerrar antes de reunir falhas e enviar um único lote corrigido e testado.
- Não duplique dispatch quando o push já dispara o workflow. Não cancele execuções sem instrução do usuário.
- Nas releases públicas Windows publique somente os Setups Inno cliente x86, cliente x64 e suporte x64. Não compilar nem publicar novos pacotes de suporte x86. Preserve os pacotes nativos de atualização nos artefatos internos e no R2 para o aplicativo.
- Reaproveitar builds NÃO permite pular a publicação estável. Mesmo com a versão já publicada, confira e complete os Setups de cliente x86/x64 e suporte x64, preservando releases históricas existentes. Preserve o tag e os bytes existentes; envie os pacotes ausentes e remova apenas os atualizadores nativos já identificados e verificados dos downloads públicos Windows. A imutabilidade dos metadados R2 continua separada dessa sincronização GitHub.
- No R2, os pacotes devem ficar uma única vez na raiz, compartilhados pelo site e atualizador. O `latest.json` de cada edição contém versão, arquivos e assinatura; não criar novas pastas de versão nem páginas `index.html` para atualizações. Preserve assinatura, hashes, tamanho e a identidade das publicações já concluídas. Erros abrem `https://bgdesk.com`.
- No Linux, atualizações DEB/RPM/Arch usam autorização gráfica Polkit; AppImage não usa root. O helper elevado revalida o feed assinado e a cópia privada do pacote antes de instalar. Preserve a checagem de sessões, os erros traduzidos e o acesso ao website; não capture senhas no aplicativo nem abra terminal.
- Preserve alterações locais e nunca imprima `.env`, credenciais ou certificados privados.

## Abas e sincronização upstream

- Antes de alterar sessões, entrada, atualizador ou integrar o RustDesk, leia [docs/unified-session-tabs.md](docs/unified-session-tabs.md) e `UPSTREAM.md`.
- Sair de uma aba remota libera toda a captura antes de selecionar qualquer outra aba; callbacks atrasados não podem reativá-la.
- Todos os tipos de sessão do suporte Flutter ficam no host principal. Fechar a janela principal confirma se houver várias sessões, oculta a janela e só então encerra as conexões. Preservar persistência/clipboard do terminal e namespaces de câmera/remoto.
- A primeira migração para revisões é manual. Preserve o comparador específico do atualizador, as assinaturas e os mapeamentos dos pacotes nativos.
