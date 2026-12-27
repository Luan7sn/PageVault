# Roadmap — PageVault

**PageVault** é uma suíte desktop *local-first* para **Windows (x64)** dedicada à gestão, auditoria, limpeza e otimização de bibliotecas locais de mangás e quadrinhos — compatível com **Mihon / Aniyomi, Komga, Kavita, Suwayomi** e leitores de `.cbz`.

Fluxo central do produto: **`Scan → Organize → Optimize → Export .cbz`** (com **Extrator** rápido pré-Organize e **Duplicate Finder** como aba dedicada de auditoria).

Modelo de distribuição e sustentabilidade: **100% Gratuito & Open-Source sob GNU GPL-3.0**, com apoio voluntário sem atrito via **Ko-fi**, **GitHub Sponsors** e **itch.io (Pay-What-You-Want `$0+`)** (sem paywall ou travas funcionais).

> **Histórico:** O roadmap anterior do *Mihon Manager* (Fases 1 a 6) foi arquivado em [roadmap-archive.md](roadmap-archive.md).

## Visão Geral das Fases

| Fase | Foco | Prioridade | Status | Impacto Principal |
|---|---|---|---|---|
| **Fase 0** | Sincronização e Reconexão da Base | Crítica | Concluída | Reconecta os módulos Rust já presentes (`optimizer.rs`, `scanner.rs`, etc.), binários e ajustes de frontend |
| **Fase 1** | Rebrand para PageVault, GPL-3.0, Presets e i18n | Alta | Concluída | Nova identidade **PageVault**, licença GPL-3.0, vocabulário neutro, presets de dispositivo e EN/PT-BR |
| **Fase 2** | Extrator Integrado e Fluxo Principal | Alta | Concluída | Extrator `.zip`/`.cbz` nativo em Rust (`legacy/Extrator.py`), Lixeira segura e Dry-Run no Organize |
| **Fase 3** | Duplicate Finder e Verificador de Integridade | Alta | Concluída | `legacy/Check Images.py` em Rust (pHash paralelo), comparação lado a lado e checagem de arquivos corrompidos |
| **Fase 4** | Metadados Mainstream, Komga/Kavita, Módulos e Configurações | Média-Alta | Concluída | AniList/MangaDex, Configurações (idioma, Light/Dark, módulos), View Tags, `ComicInfo.xml` em `.cbz` e edição em lote |
| **Fase 5** | Dashboard, Simulador de Economia e Polimento UX | Média | Concluída | Métricas de saúde da biblioteca, benchmark de 1 capítulo (WebP/AVIF/JXL), fila em lote e remoção de `legacy/` |
| **Fase 6** | Empacotamento Windows, Apoio e Lançamento `v1.0` | Média | Em andamento (pronto para publicação) | CI/CD Windows x64 (NSIS/MSI + Portable), canais Ko-fi/itch.io/Sponsors e documentação pública |

---

## Fase 0 — Sincronização e Reconexão da Base (Pré-Requisito)

**Objetivo:** Reconciliar os arquivos modificados que ficaram dessincronizados no commit parcial anterior, reconectando os módulos Rust já presentes (`archive.rs`, `fs_utils.rs`, `optimizer.rs`, `organizer.rs`, `policy.rs`, `scanner.rs`, `benchmarks.rs`) e os binários `avifenc`/`cjxl` ao restante do app.

### Tarefas

- [x] **Reconectar módulos e comandos no backend Rust**
  - Atualizar `src-tauri/src/lib.rs` para declarar todos os módulos (`archive`, `benchmarks`, `commands`, `fs_utils`, `optimizer`, `organizer`, `policy`, `scanner`, `settings`).
  - Substituir o antigo `src-tauri/src/commands.rs` monolítico (~3.800 linhas) pelo orquestrador fino expondo `scan_library`, `scan_doujinshi`, `read_comic_info`, `write_comic_info`, `run_organize`, `run_optimize`, `cancel_optimize`, `count_organizer_folders`, `count_pending_optimizations`, `check_jxl_available` e guard de concorrência (`AtomicBool`).
- [x] **Restaurar configurações multi-codec**
  - Restaurar `OutputFormat` (`webp`, `avif`, `jxl`) e parâmetros de AVIF/JXL em `src-tauri/src/settings.rs` e `src/composables/useSettings.ts`, alinhando o range de `webpMethod` (`0..=6`).
- [x] **Alinhar dependências Rust, sidecars e capabilities**
  - Atualizar `src-tauri/Cargo.toml` com `rgb`, `ravif`, `rav1e`, `avif-serialize`, `zenavif`, `zenpixels-convert`, `jxl-oxide` e remover `tauri-plugin-fs` (substituído por comandos Rust dedicados).
  - Configurar `bundle.externalBin` (`binaries/cjxl`, `binaries/avifenc`) em `src-tauri/tauri.conf.json` e limpar permissões `fs:*` em `src-tauri/capabilities/default.json`.
- [x] **Restaurar melhorias de frontend e atualizar dependências JS**
  - Atualizar `src/components/LibraryScanner.vue` (seletor de codec, cancelamento de otimização, busca e filtros rápidos *All*, *No XML*, *No Cover*), `src/composables/useDirectoryScan.ts` (via `invoke`) e `src/components/ComicInfoForm.vue` (leitura/escrita via `invoke` e batch E-Hentai).
  - Importar `src/fonts.css` em `src/main.ts`, limpar CSS/grid redundante em `src/index.pcss` e atualizar `package.json` (`vue` 3.5.x, `vite`, `vitest`, `typescript` 5.x, `vue-tsc`, `jsdom`).

### Critérios de Verificação

- `cargo test --manifest-path src-tauri/Cargo.toml` e `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` passam sem erros ou avisos.
- `npm test` e `npm run build` (`vue-tsc --noEmit && vite build`) concluem limpos.

---

## Fase 1 — Rebrand para PageVault, Licença GPL-3.0, Presets e i18n

**Objetivo:** Transformar a identidade técnica e visual do projeto em **PageVault**, adotar licença GNU GPL-3.0, remover referências pessoais ou de nicho restrito e preparar o app para o público internacional.

### Tarefas

- [x] **Identidade PageVault e diretórios padrão**
  - Atualizar nome, identificador e metadados para **PageVault** em `package.json`, `src-tauri/Cargo.toml` e `src-tauri/tauri.conf.json` (`productName: "PageVault"`, `identifier`, título da janela).
  - Alterar as pastas padrão de `Documents\Mihon Room\*` para `Documents\PageVault\{Inbox, Library, Optimized}` e gerar novos ícones do aplicativo (`src-tauri/icons/`).
- [x] **Licença GNU GPL-3.0 e atribuições de terceiros**
  - Substituir `LICENSE` (MIT) pela **GNU GPL-3.0** e atualizar o campo `license` (`GPL-3.0-only`) em `package.json` e `src-tauri/Cargo.toml`.
  - Criar `THIRD_PARTY_LICENSES.md` e um modal **About & Licenses** na UI listando `libwebp`, `libavif`/`avifenc`, `libjxl`/`cjxl` e demais dependências.
- [x] **Neutralização de vocabulário**
  - Refatorar termos de código e interface (`DoujinshiInfo` → `SeriesInfo`, rótulos para *Series / Titles / Chapters / Library*), preservando total retrocompatibilidade com arquivos `ComicInfo.xml` existentes.
- [x] **Presets de Dispositivo e perfil E-Reader**
  - Remover a nota pessoal `"2408 = a Galaxy M53 in landscape"` e substituí-la por **Presets de Dispositivo** selecionáveis em 1 clique:
    - `1600px — Tablet / 1080p`
    - `2400px — Smartphone Landscape / HiDPI`
    - `Original — Sem redimensionamento`
    - `1440px — E-Reader (Kindle / Kobo / Boox)` com opção de **escala de cinza 8-bit** para mangá P&B.
  - Permitir salvar e reutilizar presets customizados.
- [x] **Internacionalização (i18n)**
  - Configurar i18n no frontend com **Inglês (EN)** como idioma padrão e seletor para **Português (PT-BR)**.

### Critérios de Verificação

- Build limpo sem menções residuais a `"Mihon Manager"` ou `"Galaxy M53"` na interface.
- Testes automatizados cobrindo aplicação de presets, conversão para escala de cinza e troca de idioma EN/PT-BR.

---

## Fase 2 — Extrator Integrado (`.zip` / `.cbz` → Pasta) e Fluxo Principal

**Objetivo:** Integrar a extração de arquivos compactados diretamente no fluxo do PageVault e tornar o pipeline `Scan → Organize → Optimize → Export .cbz` evidente e seguro na interface.

### Tarefas

- [x] **Portar `legacy/Extrator.py` para Rust (`src-tauri/src/extractor.rs`)**
  - Habilitar a feature `deflate` na crate `zip` para suportar arquivos `.zip` e `.cbz` comprimidos.
  - Implementar extração paralela/com progresso em tempo real, proteção contra *Zip Slip* (path traversal), detecção de subpasta raiz redundante (evitando `Titulo/Titulo/01.jpg`) e reporte claro de arquivos corrompidos.
- [x] **Limpeza segura via Lixeira do Windows**
  - Integrar a crate `trash` para enviar os `.zip`/`.cbz` originais opcionalmente à **Lixeira do Windows** após extração bem-sucedida (nunca exclusão irreversível direta por padrão).
- [x] **Integração na UI e destaque do fluxo principal**
  - Expor o **Extrator** como ação rápida / menu de contexto antes do **Organize** (tanto para a pasta *Inbox/Organizer* quanto para pastas avulsas).
  - Destacar na navegação principal o fluxo `Scan → Organize → Optimize → Export .cbz` e adicionar pré-visualização (**Dry-Run**) listando as alterações antes de mover pastas no Organize.

### Critérios de Verificação

- Testes unitários em Rust cobrindo extração `.zip`/`.cbz`, prevenção de *Zip Slip*, tratamento de arquivo corrompido e achatamento de subpasta redundante.
- Teste manual no Windows validando o fluxo completo `Extract → Organize → Optimize → Export .cbz`.

---

## Fase 3 — Duplicate Finder (`Check Images` em Rust) e Verificador de Integridade

**Objetivo:** Portar o detector perceptual de duplicatas para uma aba dedicada de alta performance e adicionar checagem de integridade da biblioteca antes da otimização.

### Tarefas

- [x] **Portar `legacy/Check Images.py` para Rust (`src-tauri/src/duplicates.rs`)**
  - Implementar cálculo paralelo via `rayon` combinando hash exato (filtro rápido) e **perceptual hash (pHash / dHash)** com tolerância/distância de Hamming configurável (`0..=10`, padrão `5`).
- [x] **Aba dedicada `Duplicate Finder` com 2 modos**
  - **Comparar 2 Pastas:** pasta *Novas* vs pasta *Referência/Biblioteca* (preservando a pasta de referência intacta, como no script original).
  - **Duplicatas Internas:** detectar páginas repetidas dentro de capítulos ou títulos duplicados na biblioteca.
- [x] **Comparação visual e ação segura**
  - Exibir pares lado a lado com miniaturas, resolução, formato, tamanho em KB e grau de similaridade.
  - Adicionar **auto-seleção inteligente** (*manter maior resolução / manter referência*), modo **Simulação (Dry-Run)** e envio seguro dos descartados para a **Lixeira do Windows**.
- [x] **Verificador de Integridade da Biblioteca**
  - Detectar arquivos `.cbz`/`.zip` corrompidos, imagens truncadas/0 bytes e capítulos vazios antes de iniciar conversões longas.

### Critérios de Verificação

- Testes unitários em Rust validando detecção de imagens idênticas, redimensionadas/recompressões semelhantes e imagens distintas (sem falsos positivos acima da tolerância).
- Validação de performance em lote e envio seguro de duplicatas selecionadas para a Lixeira.

---

## Fase 4 — Metadados Mainstream, Compatibilidade Komga/Kavita, Módulos e Configurações

**Objetivo:** Ampliar o público do PageVault com fontes mainstream de metadados, suportar servidores/leitores populares, isolar fontes extras em módulos opcionais e oferecer um painel extensível de configurações e visualização de tags.

### Tarefas

- [x] **Painel de Configurações (ícone de engrenagem no header)**
  - Substituir o seletor inline de idioma (`EN` / `PT-BR`) no header (`src/App.vue`) por um ícone de **engrenagem (Configurações)** abrindo um modal/painel centralizado e extensível para futuras configurações do app.
  - **Seletor de idioma (`<select>`):** trocar os botões fixos por um `<select>` preparado para receber novos idiomas futuramente.
  - **Tema Light / Dark:** adicionar alternância entre modo claro e escuro com persistência nas preferências.
  - **Painel de Módulos (ativar/desativar):** permitir habilitar e desabilitar módulos opcionais instalados — começando pelo módulo opcional **NSFW** (extração de metadados de sites de doujinshi), mantendo o núcleo do PageVault neutro por padrão e com arquitetura pronta para novos módulos no futuro.
- [x] **Visualizador de Tags (`View Tags`) no editor de metadados**
  - Substituir o botão `"Filter Tags"` em `src/components/ComicInfoForm.vue` por `"View Tags"` (`Ver Tags`).
  - Ao clicar, exibir uma caixa/modal listando todas as tags que serão adicionadas em **ordem alfabética**, dispostas em **formato de grade** para facilitar a visualização e conferência rápida antes de salvar.

- [x] **Provedores oficiais de metadados mainstream**
  - Integrar **AniList** (GraphQL), **MangaDex** (REST) e **MangaUpdates** (opcional) para preenchimento automático de título, autores, sinopse, gêneros/tags, idioma e status.
- [x] **Arquitetura de plugins opcionais de metadados**
  - Criar carregamento de plugins externos a partir de `%APPDATA%\PageVault\plugins` via manifesto declarativo.
  - Extrair as integrações atuais (**E-Hentai/ExHentai** e **niyaniya.moe**) e suas listas específicas de tags para um módulo/repositório opcional separado (`pagevault-plugins`), mantendo o núcleo oficial do PageVault 100% neutro.
- [x] **Compatibilidade explícita Mihon vs Komga/Kavita**
  - Adicionar seletor de formato de destino de metadados:
    - **Mihon / Aniyomi:** `ComicInfo.xml` na pasta da série;
    - **Komga / Kavita:** `ComicInfo.xml` embutido dentro de cada arquivo `.cbz`;
    - **Híbrido:** gera em ambos os locais.
- [x] **Edição em lote de metadados**
  - Permitir selecionar múltiplas séries no scanner e aplicar idioma, status, tags ou autor em uma única operação.

### Critérios de Verificação

- Testes unitários para os parsers AniList/MangaDex, carregamento de plugin opcional e geração de `.cbz` com `ComicInfo.xml` interno válido.
- Testes automatizados cobrindo o painel de Configurações (troca de idioma via `<select>`, alternância e persistência de tema Light/Dark, ativação/desativação de módulos) e o modal `View Tags` (ordenação alfabética e exibição em grade).
- Validação manual da leitura de metadados e capas no Mihon e no Komga/Kavita.

---

## Fase 5 — Dashboard de Auditoria, Simulador de Economia e Polimento de UX

**Objetivo:** Elevar a percepção de qualidade do aplicativo com métricas claras de economia, ferramentas de decisão pré-conversão e acabamento visual.

### Tarefas

- [x] **Dashboard de Saúde da Biblioteca**
  - Adicionar cards resumo no topo do Scanner: total de séries, capítulos e páginas, tamanho total em disco, alertas clicáveis (*sem capa*, *sem ComicInfo.xml*, *arquivos corrompidos*) e resumo de espaço economizado após otimizações.
- [x] **Simulador de Economia (Benchmark de 1 Capítulo)**
  - Permitir selecionar um capítulo e rodar um teste rápido comparando **Original vs WebP vs AVIF vs JPEG XL** (tamanho final, redução percentual e estimativa de tempo para toda a biblioteca).
- [x] **Produtividade e acabamento de UX**
  - Suporte a fila em lote / perfis salvos, *drag-and-drop* de pastas na janela, atalhos de teclado e visualizador integrado de logs de erro da execução.
- [x] **Limpeza final de código legado**
  - Remover a pasta `legacy/` (`Weight Reduction Multiprocessing.py`, `Extrator.py`, `Check Images.py`) após confirmar 100% de paridade funcional no PageVault.

### Critérios de Verificação

- `cargo test`, `cargo clippy`, `npm test` e `npm run build` passando sem avisos.
- Auditoria de acessibilidade por teclado e teste ponta a ponta em uma biblioteca real no Windows.

---

## Fase 6 — Empacotamento Windows, Apoio Comunitário e Lançamento `v1.0`

**Objetivo:** Automatizar releases confiáveis para Windows, estruturar canais de apoio voluntário sem atrito e publicar a versão 1.0 para a comunidade.

### Tarefas

- [x] **CI/CD e Artefatos Windows (x64)**
  - Configurar GitHub Actions executando testes/lint em cada push e gerando releases automáticas: instalador **NSIS/MSI** + build **Portable `.zip`** (validando presença dos sidecars `avifenc`/`cjxl` e gerando `SHA256SUMS.txt`).
- [x] **Canais de apoio voluntário sem atrito**
  - Adicionar links discretos (e opção para ocultar nas configurações) para **Ko-fi** e **GitHub Sponsors** no header/About.
  - Exibir mensagem sutil de gratidão no resumo pós-otimização (ex.: *"PageVault economizou 42,8 GB (61%) — se foi útil, apoie no Ko-fi"*).
- [x] **Documentação pública e governança**
  - Escrever `README.md` em Inglês (com guia/resumo em PT-BR) destacando `Scan → Organize → Optimize → Export .cbz`, screenshots/GIFs, guia para Mihon/Komga/Kavita, `CONTRIBUTING.md`, `SECURITY.md`, templates de Issues e `CHANGELOG.md`.
- [ ] **Publicação `v1.0`** *(kit de lançamento em `docs/RELEASE_v1.0.md` e artefatos Windows x64 locais prontos; pendente apenas envio da tag `v1.0.0`, publicação externa no GitHub Releases / itch.io / Ko-fi e smoke-test em Windows limpo)*
  - Publicar release no **GitHub Releases**, criar página no **itch.io** configurada como **Pay-What-You-Want (`$0+`)** e página no **Ko-fi**, preparando material de apresentação para comunidades (r/mangacollectors, r/selfhosted, r/DataHoarder).

### Critérios de Verificação

- Instalação limpa do instalador NSIS/MSI e execução do pacote Portable em ambiente Windows limpo, validando WebP, AVIF, JPEG XL, Extrator, Duplicate Finder e exportação `.cbz`.

---

## Backlog Pós-1.0 (Futuro)

### 1. Pipeline de Imagem Inteligente (Candidatos prioritários para `v1.1`)

- **Tratamento de Páginas Duplas (*Double-Page Spreads*):** detecção automática por proporção (`width > height × 1.2`) com modos opcionais: *Preservar largura dupla* (`2× max_width`) e *Dividir automaticamente* respeitando direção de leitura (**RTL** para mangá / **LTR** para HQ).
- ***Smart Grayscale* (P&B Automático por Página):** detecção de páginas monocromáticas com tolerância de saturação/croma para converter scans P&B em 8-bit grayscale mantendo capas e páginas coloridas em cores.
- **Comparador Visual A/B no Simulador de Economia:** slider interativo antes/depois com zoom `100%`/`200%` para inspecionar nitidez de traços e retículas entre Original, WebP, AVIF e JPEG XL.
- **Auto-Crop de Margens Sólidas:** remoção automática de bordas brancas/pretas com tolerância configurável antes do redimensionamento.
- **Fatiador de Webtoons (*Long-Strip Slicer*):** corte automático de tiras verticais longas em pontos de cor uniforme entre painéis, evitando limites de encoder (como `16383px` no WebP) e melhorando a leitura.

### 2. Gestão de Biblioteca e Qualidade de Vida

- **Renomeador de Capítulos em Lote + Detector de Lacunas (*Gap Detector*):** templates configuráveis (ex.: `Vol.{vol:02} Ch.{ch:03}`), Dry-Run, normalização de zeros à esquerda e alertas no Dashboard quando faltarem capítulos na sequência.
- **Seletor Visual de Capa (*Cover Picker*):** escolher qualquer página interna como capa, importar imagem por drag-and-drop ou baixar capa oficial em alta resolução via AniList/MangaDex.
- **Empacotador de Volumes (*Merge / Split Chapters*):** agrupar capítulos soltos em volumes `.cbz` únicos ou dividir volumes em capítulos individuais.
- **Preview Rápido de Capítulo & Limpeza de Créditos:** visualizador leve de miniaturas para conferir ordem, rotacionar páginas e remover páginas de créditos/recrutamento repetidas (reaproveitando o motor de pHash para detecção em lote, com envio seguro à Lixeira do Windows).

### 3. Performance, Confiabilidade e Ergonomia

- **Controle de CPU/Threads, Prioridade Baixa e Notificação:** limite configurável de threads (`50% / 75% / 100%`), execução em prioridade `BELOW_NORMAL` no Windows, suporte a **Pausar/Retomar** e notificação nativa do Windows (Toast) ao concluir filas longas.
- **Desfazer (*Undo*) do Último Organize:** registro transacional das movimentações da última execução do Organize para reverter alterações em 1 clique.
- **Índice / Cache Local (SQLite):** cache de metadados, tamanhos e pHashes por `mtime` para acelerar abertura, filtros avançados e Duplicate Finder em bibliotecas muito grandes.

### 4. Formatos, Ecossistema e Distribuição

- **Formatos Compactados Adicionais & PDF:** suporte a `.cbr` / `.rar` / `.cb7` / `.7z` e extração de imagens embutidas de arquivos `.pdf`.
- **Exportação `.epub` / `.kepub` para E-Readers:** empacotamento direto para Kindle e Kobo integrado ao pipeline.
- **Múltiplos Perfis de Saída & Sync Incremental:** manter uma `Library` master e sincronizar apenas novos capítulos para múltiplos destinos/dispositivos (ex.: servidor Komga em AVIF + cartão SD do e-reader em Grayscale).
- **Pasta Monitorada (*Watch Folder*) & CLI Headless:** monitoramento opcional da pasta `Inbox` e modo CLI para automação em scripts (`r/selfhosted`, `r/DataHoarder`).
- **Auto-Updater Embutido:** atualização integrada no aplicativo (`tauri-plugin-updater`).
- **Microsoft Store (Opcional):** pacote assinado por preço baixo de conveniência, sem aviso do SmartScreen e com auto-update, mantendo o GitHub 100% gratuito.
- **Expansão Multiplataforma:** builds para Linux (AppImage/Flatpak) e macOS.
