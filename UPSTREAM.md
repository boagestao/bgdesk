# Sincronização BGDesk / RustDesk

A versão 1.5.3 do código foi integrada de `rustdesk/rustdesk`, branch `master`,
commit `1210eb292c7b91b2435b7f53b5e4ae57a3805cca` (28/11/2026), com
`hbb_common` em `450cc1d7b729cfa8d19b5a7527c9cc2fe54cf5eb`. As referências
completas estão em [.upstream-rustdesk.json](.upstream-rustdesk.json).

A sincronização anterior (1.5.1, commit `53996e3c4`) é a base de três vias
desta integração; o commit real do RustDesk é o segundo pai do merge. O
histórico inicial do BGDesk contém um snapshot da versão 1.4.8.

## Decisões da integração 1.5.3

Os recursos BGDesk prevalecem sobre o upstream. Pontos resolvidos manualmente:

- DRM no Linux: o upstream passou a exigir `allow-drm-capture` (padrão desligado).
  O BGDesk mantém a captura DRM do Wayland ligada por padrão nos pacotes nativos:
  `DEFAULT_SETTINGS` do `hbb_common` define `allow-drm-capture=Y` no Linux, e o
  usuário ainda pode desligar (grava `N`). Empacotamento DEB/RPM/Arch, `build.py`
  e `flutter-build.yml` seguem o fluxo DRM próprio do BGDesk
  (`scripts/stage-linux-drm.py`). O aviso experimental de Wayland continua omitido.
- Servidor de API fixo do BGDesk (`get_api_server_`) e remoção de segredos de
  servidor nas opções/IPC (`Config2::into_public` também no snapshot de dispositivos
  confiáveis). `websocket-port` vale para os servidores compilados do BGDesk, pois
  não existe `EXE_RENDEZVOUS_SERVER`. A mensagem de falha TCP continua sem o endereço do servidor,
  preservando a causa na cadeia do erro.
- Abas unificadas: o novo `loginMethod` é repassado ao host e às abas de terminal.
  Após o login, o diálogo de espera por aprovação do upstream mantém o fechamento
  vinculado ao `sessionId`.
- Flutter 3.47 compila as fontes commitadas: a correção de cursor em
  `DialogTextField` (`selectAllOnFocus`) foi aplicada diretamente.
- Android: `MainApplication.kt` e `android:name=".MainApplication"` foram restaurados.
  A nova transferência por pastas SAF e o verificador TLS da plataforma dependem
  do contexto da aplicação.
- Windows: o runner desliga o Impeller somente na edição cliente (`UseSkiaRenderer` em `flutter/windows/runner/main.cpp`).
  O Flutter 3.47 passou a usá-lo por padrão no Windows; ele não tem alternativa por software
  e computadores antigos ficavam com a janela branca. O suporte roda em máquinas modernas
  e mantém o padrão do Flutter, por decisão do usuário. Ao trocar de Flutter, confirme que
  `DartProject::set_impeller_switch` ainda existe: sem ele a função não faz nada.
- Windows: o runner Flutter trata `--service-control` antes de carregar `libbgdesk.dll`.
- macOS: entitlements com câmera (View Camera) somados à desabilitação de validação de bibliotecas.
- macOS: cópia de arquivos pelo clipboard pede blocos de 1 MiB com prazo de 60 s,
  pois compartilha o transporte da sessão remota. O arquivo temporário do Finder e
  seu observador duram até substituição/limpeza do clipboard; preserve novas tentativas
  de colar e o reconhecimento dos caminhos `/tmp` e `/private/tmp` para evitar eco.
- Traduções: chaves e textos `RustDesk` são renomeados para `BGDesk`, inclusive
  `BGDesk storage`. As chaves próprias, como `connection_failed_check_internet`,
  são preservadas. `selinux_tip` saiu junto com o cartão removido no upstream.
- Transferência de arquivos, câmera, terminal e túnel abertos a partir de uma sessão
  aceita por clique herdam a autorização da sessão remota ativa (mesmo controlador e
  ID de sessão), sem novo aceite, por um segredo aleatório que o host envia no login
  criptografado da sessão (campo 1000 de `LoginRequest`/`LoginResponse`). Preserve
  `SessionGrant`, `live_remote_session_auth`, `session_grant` no token de `get_conn_token`
  e o número 1000 desses campos ao integrar mudanças de login ou do `message.proto` do upstream.
  O mesmo segredo retoma a sessão remota após queda de rede sem novo aceite
  (`RESUMABLE_GRANTS`, revogado em fechamentos explícitos). No Flutter, a reconexão
  automática dura 10 s; depois, ou antes do primeiro login, aparece o diálogo
  Reconectar/Cancelar (`connectionErrorAction`). Detalhes no guia de abas.
- Versão mínima no servidor (`bgdesk-server`, `--min-version`): técnico desatualizado
  é recusado pelo próprio servidor; cliente desatualizado conecta e o servidor marca
  `bgdesk_peer_outdated` (campo 1000 de `PunchHoleResponse`/`RelayResponse` em
  `libs/hbb_common/protos/rendezvous.proto`). O app mostra uma notificação por sessão
  (`warn_if_peer_outdated`, chave `bgdesk-peer-outdated-tip`). Preserve esses campos e o
  `rerun-if-changed` do proto no `build.rs` do `hbb_common`.
- Telas compartilhadas pelo navegador (bgdesk.com/tela) não são registradas: o hbbs reserva a elas
  os IDs de nove dígitos iniciados por 9, novos a cada vez. `is_ephemeral_id` (`config.rs`) os deixa
  fora de `PeerConfig` (recentes, favoritos, autocompletar) e do último ID; as preferências valem só
  durante a sessão, em `LoginConfigHandler::load_config`. Não decida pelo ícone: a página informa o
  sistema real, como "Windows".
- Miniatura do wallpaper no card do cliente (`src/wallpaper_thumbnail.rs`): 15 s após
  autorizar uma sessão remota, o host gera um JPEG de até 480 px em uma thread separada e o envia
  em `Misc.bgdesk_wallpaper_thumbnail` (campo 1000 do `message.proto`). O suporte valida tamanho e
  dimensões e grava `peers/<id>.jpg` ao lado do `.toml`. Preserve o número do campo, a leitura
  antes do `WallPaperRemover` e, no Windows, a leitura com o token do usuário (o serviço é SYSTEM).
  No Linux, `src/platform/linux_wallpaper.rs` procura o programa que desenha o fundo e usa o
  ambiente dele: o servidor instalado não recebe `XDG_CURRENT_DESKTOP`, então a crate `wallpaper`
  não serve ali. JPEG XL e SVG (padrões do GNOME e do XFCE) são decodificados pelo GdkPixbuf.
- Removidos novamente: READMEs/CONTRIBUTING traduzidos, `GEMINI.md`, template de PR e
  `pr-evidence-check.yml` do upstream, `pubspec.lock` e o patch duplicado do mfx-dispatch.

## Personalizações mantidas

- Janela unificada do suporte Flutter para remoto, arquivos, câmera, terminal e
  túneis, fechamento macOS com confirmação por quantidade de sessões e liberação
  de captura ao trocar de aba,
  revisões numéricas BGDesk e Windows x86 somente cliente. Antes de integrar novos
  commits, ler [o guia de preservação e testes](docs/unified-session-tabs.md).
- Classe/ID Linux próprio do gerenciador de conexões recebidas (`--cm`), com
  valor `bgdesk.connection-manager`, para regras do Hyprland/gerenciador de janelas.

- Identidade BGDesk, identificadores de aplicativo, recursos e nomes dos pacotes.
- Submódulo privado `config`, geração das configurações no build e proteção das
  opções de servidor na interface/IPC.
- Validação de licença e edição `incoming-only`.
- Scripts e pipelines próprios de build, assinatura e instalação.
- Flutter stable 3.47.2 no macOS, codegen com Freezed no Flutter 3.44.4 e ajustes
  de ciclo de vida das janelas de sessão.

## Bibliotecas e atualizações futuras

O upstream mantém `libs/hbb_common` como submódulo. No BGDesk esse diretório
continua versionado diretamente, pois contém a integração com a configuração
privada. O novo `libs/base` contém código e protocolos transferidos do
`hbb_common`; preserve essa divisão ao atualizar as bibliotecas e a ponte FFI.
Não adicione um segundo submódulo em `libs/hbb_common`.

Para a próxima sincronização, execute `git fetch upstream master --tags`,
compare com o commit registrado no manifesto e obtenha também o commit de
`hbb_common` apontado pelo upstream. Compare essa biblioteca como arquivos
versionados, usando o commit anterior do manifesto como base. Resolva os
conflitos mantendo as personalizações acima e atualize o manifesto.
`scripts/update-rustdesk.sh` é um auxiliar de cópia e relatório; seus avisos de
merge manual devem ser resolvidos antes de finalizar uma atualização.
O script de branding preserva versões. A base upstream é 1.5.3, enquanto a
versão do aplicativo é 1.5.4-1 (Flutter 1.5.4-1+82), por instrução do usuário; não redefinir a revisão
nem os locks ao reaplicar branding. A primeira migração é manual.

## Atualizador assinado

O fluxo Linux instala DEB/RPM/Arch após autorização gráfica Polkit e substitui
AppImage sem root. Preserve a revalidação do feed e da cópia do pacote no helper
privilegiado, a identificação do pacote instalado e o tratamento traduzido de
falhas com acesso a `https://bgdesk.com`.

As URLs de atualização aceitam somente releases de `boagestao/bgdesk`, e o
identificador de pacote público é `bgdesk`. O formato de metadados e o contexto
criptográfico continuam compatíveis com as ferramentas de `res/update`.

As chaves oficiais de assinatura do RustDesk foram removidas da lista de
confiança do BGDesk. Antes de habilitar atualizações assinadas, configure as
chaves públicas próprias em `src/update_metadata.rs`. O canal online usa um único
`latest.json` por edição, com versão, arquivos e assinatura embutida; não cria pastas
por versão. O fluxo offline conserva `bgdesk-update.json` e sua assinatura. Para atualização offline de um cliente
personalizado, use seu bundle ID como `--package-id`. A verificação automática
permanece desabilitada para clientes personalizados, como anteriormente.

## Validação local

```sh
source "$HOME/.cargo/env"
export VCPKG_ROOT="$HOME/.bin/vcpkg"
cargo check --release --features flutter
cargo check --release --features flutter,incoming-only
cargo test --release -p hbb_common --lib config::tests -- --test-threads=1
cargo test --release --features flutter --lib update_metadata
bash scripts/check-linux-build-paths.sh
cd flutter
flutter pub get
flutter analyze --no-fatal-infos --no-fatal-warnings
flutter test
cd ..
bash scripts/patch-flutter-web-deps.sh
cd flutter
flutter test --platform chrome test/floating_mouse_hold_test.dart
```

A ponte é versionada. Regere com `bash scripts/generate-bridge.sh` quando
`python3 scripts/ci/bridge.py --check` falhar e envie os arquivos gerados com
`flutter/bridge.sha256` no mesmo commit. Em conflito de merge na ponte, não edite à mão: regere.

Validação da integração 1.5.3 em macOS arm64: `cargo check --release` das
edições padrão e `incoming-only`, ponte regenerada, 30 testes de configuração do
`hbb_common`, 16 de metadados/atualização Rust, 224 testes Flutter (2 pulados),
`flutter analyze` sem erros, 102 testes Python de CI, 26 de `res/update` e as 91
verificações de caminhos Linux passaram.

Os testes Rust nunca gravam a configuração real: `hbb_common` usa uma pasta temporária
em `cfg(test)` e, nos testes do app, pela feature `isolated-test-config` (ligada só nas
dev-dependencies). Antes disso, `cargo test` sobrescrevia `BGDesk.toml`/`BGDesk2.toml` da
máquina (ID de teste `987654321` e `allow-websocket`), e as falhas de TCP local vinham disso.
Preserve esse isolamento ao integrar testes do upstream. Com ele, `cargo test --lib`
(289) e `cargo test -p hbb_common --lib` (107) passam por completo.
Builds completos de distribuição e testes em Windows, Linux, Android e iOS não
foram executados nesta sincronização.

Na revisão 1.5.3-8, os 14 testes Python de metadados, sete do website e 102 de CI
(quatro pulados), além das 91 checagens de caminhos, passaram em Linux. A execução
Rust local parou na dependência `openssl-sys`, incompatível com o OpenSSL 4 instalado.
Os novos testes nativos de clipboard e a reprodução Windows → Finder com vídeo ativo,
arquivo grande, conexão lenta e nova tentativa de Cmd+V ainda precisam rodar em macOS.
