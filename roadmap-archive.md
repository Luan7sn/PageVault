# Roadmap Archive — Mihon Manager

Este arquivo registra as fases já concluídas e arquivadas do [roadmap.md](roadmap.md).

---

## Fase 1 — Estabilização, Bugs Críticos e Acessibilidade Básica *(Concluída)*

**Objetivo:** Corrigir bugs funcionais, alinhar comportamentos inconsistentes entre fluxos da UI/backend e restaurar a suíte de testes 100% verde.

### Tarefas

- [x] **Corrigir teste e acessibilidade da lista de doujinshis**
  - Atualizar `src/components/LibraryScanner.spec.ts` para interagir com o card `.row-card-interactive` em vez do botão `Edit` removido.
  - Tornar cada item da lista em `src/components/LibraryScanner.vue` acessível por teclado (`<button type="button">` com foco visível).
- [x] **Sincronizar `draftSettings` após salvar configurações**
  - Em `src/components/LibraryScanner.vue` (`handleSaveSettings`), atualizar `draftSettings.value` com os valores sanitizados retornados por `saveSettings` (`savedSettings.value`) em vez de manter a cópia pré-envio.
- [x] **Tratar `isRefreshing` nos controles de scan**
  - Atualizar os botões *Rescan* e *Select Directory* em `src/components/LibraryScanner.vue` para também considerar `isRefreshing` (de `src/composables/useDirectoryScan.ts`), evitando cliques silenciosamente ignorados durante a revalidação em segundo plano.
- [x] **Adicionar estados de carregamento e bloqueio contra duplo clique no editor**
  - Em `src/components/ComicInfoForm.vue`, desabilitar os botões de ação e exibir feedback visual de carregamento durante `handleLink`, `handleNiyaniyaLink`, `handleSecondaryLinks` e `handleSubmit` (evitando requisições concorrentes e esgotamento do rate limit de `niyaniya.moe`).
- [x] **Padronizar filtro automático de tags e persistência do aviso `unknownTags`**
  - Aplicar `applyTagFilter()` automaticamente em `handleLink` (E-Hentai) em `src/components/ComicInfoForm.vue`, alinhando o comportamento com `handleNiyaniyaLink` e `handleSecondaryLinks`.
  - Manter `unknownTags` visível no banner inline até o usuário editar o campo de tags ou limpar o formulário, removendo a limpeza imediata após o fechamento do modal em `reportUnknownTags`.
- [x] **Refletir retomada (`.optimize-done`) no contador de pendências**
  - Fazer `pending_folders` em `src-tauri/src/commands.rs` consultar `read_done_folders_readonly`, garantindo que o contador da UI mostre o progresso já concluído após uma execução interrompida sem remover logs na leitura.
- [x] **Ordenação natural na escolha da capa do organizador**
  - Substituir `images.sort()` (ordenação ASCII) por ordenação natural em `organize_single_folder` (`src-tauri/src/commands.rs`), garantindo que `2.jpg` venha antes de `10.jpg` ao gerar `cover.<ext>`.
- [x] **Fallback cross-device ao mover pastas no organizador**
  - Em `organize` (`src-tauri/src/commands.rs`), adicionar fallback de cópia recursiva + remoção da origem quando `fs::rename` falhar por `organizer_path` e `library_path` estarem em partições/drives diferentes.
- [x] **Ordem determinística de arquivos no `.cbz`**
  - Ordenar as entradas naturalmente antes de gravar no ZIP em `write_archive` (`src-tauri/src/commands.rs`) para gerar arquivos `.cbz` previsíveis independentemente da ordem do sistema de arquivos.

### Critérios de Verificação

- `npm test` passa todos os testes sem falhas (incluindo `LibraryScanner.spec.ts`).
- `npm run build` (`vue-tsc --noEmit && vite build`) conclui sem erros.
- `cargo test --manifest-path src-tauri/Cargo.toml` e `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets` passam sem erros ou avisos.

---

## Fase 2 — Pipeline Rust, Melhorias no WebP e Controle de Execução *(Concluída)*

**Objetivo:** Reduzir alocações e I/O no hot path do otimizador, aplicar melhorias de compressão no WebP sem perda perceptível e adicionar controle seguro de concorrência e cancelamento.

### Tarefas

- [x] **Reutilizar `fir::Resizer` por thread worker e `WebPConfig` fora do loop**
  - Substituir `par_iter().for_each(...)` por `par_iter().for_each_init(fir::Resizer::new, ...)` em `optimize` (`src-tauri/src/commands.rs`) para reaproveitar os buffers internos do `fast_image_resize::Resizer`.
  - Construir `webp_config(&options)` uma única vez antes do loop paralelo e passá-lo por referência.
- [x] **Leitura apenas do cabeçalho para `.webp` mantidos (`Kept`)**
  - Promover a função `read_head` (4 KiB) dos testes para o código de produção em `src-tauri/src/commands.rs` para inspecionar `webp::BitstreamFeatures` sem carregar o arquivo inteiro em RAM, eliminando a leitura dupla (`fs::read` + `fs::copy`) em páginas `Kept`.
- [x] **Eliminar alocações de extensão e chamadas `stat` redundantes**
  - Substituir `lowercase_extension(path)` por comparação zero-allocation usando `eq_ignore_ascii_case` sobre `path.extension().and_then(|e| e.to_str())`.
  - Remover a chamada redundante a `create_folder(destination_folder)` dentro de `process_file` quando a criação prévia via `create_destination_folders` já tiver garantido o diretório.
- [x] **Melhorias de compressão no encoder WebP**
  - Descartar canal alpha inútil em imagens `RGBA8` 100% opacas (`a == 255` em todos os pixels → codificar como RGB).
  - *Size guard*: para originais já suportados pelo Mihon (`.jpg`/`.jpeg`/`.webp`) quando o `.webp` gerado não economizar (ex.: ficar maior ou economizar < 5%), manter o arquivo original.
  - Limpeza conservadora de ruído de cor em páginas P&B (detectar páginas acromáticas e normalizar para cinza puro antes do encode para zerar bits de crominância).
  - Avaliar e ajustar filtro de downscale (`CatmullRom` / `Mitchell` / `Hamming` no `fast_image_resize`) para reduzir *ringing* em texto/line art.
  - Ajustar `WebPConfig` (`use_sharp_yuv = 1`, `autofilter = 1`, qualidade adaptativa opcional) e atualizar a assinatura `.optimize-policy` com validação via harness de benchmark (`measures_the_encoder_choices`).
- [x] **Guard de concorrência no backend e cancelamento cooperativo**
  - Registrar estado gerenciado pelo Tauri com `AtomicBool` para impedir execuções simultâneas de `run_organize` e `run_optimize`.
  - Adicionar `AtomicBool` de cancelamento verificado no `par_iter` de `optimize`, expor o comando `cancel_optimize` e adicionar botão *Cancel* na barra de progresso de `src/components/LibraryScanner.vue`, preservando o progresso já gravado em `.optimize-done`.

### Critérios de Verificação

- `cargo test --manifest-path src-tauri/Cargo.toml` e `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets` passam sem avisos.
- `npm test` e `npm run build` passam após ajustes na UI de cancelamento.
- Benchmarks (`measures_the_cost_of_each_phase` e `measures_the_encoder_choices`) confirmam menor uso de memória/tempo e economia adicional de bytes no WebP mantendo PSNR/SSIM.

---

## Fase 3 — Suporte Multi-Codec (AVIF + JPEG XL) e Seletor de Formato *(Concluída em 2026-11-23)*

**Objetivo:** Permitir escolher entre WebP, AVIF e JPEG XL (JXL) nas opções de otimização, maximizando a economia de espaço para leitura no Galaxy M53 na horizontal.

### Tarefas

- [x] **Estender configurações e assinatura de política (`settings.rs` / `useSettings.ts`)**
  - Adicionar `outputFormat` (`webp` | `avif` | `jxl`) e parâmetros específicos de encoder (`avifQuality`, `avifSpeed`, `jxlQuality`, `jxlEffort`, `jxlLosslessJpeg`) em `src-tauri/src/settings.rs` e `src/composables/useSettings.ts`, com fallback seguro para `webp` em `settings.json` antigos ou valores desconhecidos.
  - Incluir `outputFormat` e parâmetros ativos na assinatura de `.optimize-policy` (`OptimizeOptions::signature`, `POLICY_VERSION = 3`) e atualizar `CHAPTER_PAGE_EXTENSIONS`, `PAGE_EXTENSIONS`, `SIZE_GUARDED_EXTENSIONS`, `CONVERTIBLE_EXTENSIONS` e `IMAGE_EXTENSIONS` para reconhecer `.avif` e `.jxl`.
- [x] **Seletor de formato de saída na interface**
  - Adicionar seletor de formato (`WebP`, `AVIF`, `JPEG XL`), campos específicos do formato ativo, aviso de disponibilidade de `cjxl` (`check_jxl_available`) e dicas contextuais no painel *Folders and optimizer* em `src/components/LibraryScanner.vue`, refletindo o formato ativo também no modal de confirmação de *Optimize Images* e no resumo pós-salvamento.
- [x] **Encoder AVIF nativo em Rust (`ravif` / `rav1e`)**
  - Integrar `ravif` (`default-features = false`), `rav1e`, `avif-serialize`, `zenavif` e `zenpixels-convert` em `src-tauri/Cargo.toml` e implementar encoding AVIF em paralelo via `rayon`, usando codificação monocromática real (YUV 4:0:0 `ChromaSampling::Cs400`) para páginas P&B e mantendo guarda para `.avif` já otimizados ou animados.
- [x] **Encoder JPEG XL (`cjxl.exe` sidecar)**
  - Provisionar o binário oficial `cjxl-x86_64-pc-windows-msvc.exe` (v0.13.0) como *sidecar* (`externalBin` em `src-tauri/tauri.conf.json`, `tauri-plugin-shell` e permissão `shell:allow-execute` em `capabilities/default.json`), evitando necessidade de CMake no build.
  - Integrar `jxl-oxide` para inspeção/decode pure Rust e implementar pipeline JXL com suporte a recompressão *lossless* de JPEGs (`--lossless_jpeg=1`) quando não houver resize, além de tratamento claro caso o binário não esteja disponível.
- [x] **Comparativo de codecs no harness de medição**
  - Estender os testes unitários e adicionar `measures_the_codec_comparison` (`#[ignore]`) em `src-tauri/src/commands.rs` para comparar WebP vs AVIF vs JXL na biblioteca real (bytes, tempo, PSNR/SSIM).

### Critérios de Verificação

- `cargo test --manifest-path src-tauri/Cargo.toml` (46 testes passando), `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`, `npm test` (96 testes passando) e `npm run build` concluídos sem erros ou avisos.
- Teste manual no Galaxy M53 (Mihon/Aniyomi) validando fluidez e qualidade visual de `.cbz` com páginas AVIF e JXL *(validação pendente em dispositivo físico pelo usuário)*.

---

## Fase 4 — Migração do Scanner e FS para Rust (IPC e Permissões) *(Concluída em 2026-11-23)*

**Objetivo:** Eliminar o gargalo de milhares de chamadas IPC no scan de bibliotecas grandes e resolver o bloqueio de permissão do `plugin-fs` ao reabrir pastas fora de `$DOCUMENT`, `$DOWNLOAD` e `$DESKTOP`.

### Tarefas

- [x] **Criar comando Rust `scan_library` paralelo**
  - Implementados `scan_library` (paralelo via `rayon` + `spawn_blocking`) e `scan_doujinshi` em `src-tauri/src/commands.rs`, percorrendo a biblioteca, contando capítulos/páginas, ordenando naturalmente e detectando `cover.*` e `ComicInfo.xml` em um único round-trip IPC.
  - Unificada a lista de extensões suportadas no backend (`PAGE_EXTENSIONS`), eliminando `IMAGE_EXTENSIONS` e a ordenação por arquivo de página em `src/composables/useDirectoryScan.ts`.
- [x] **Enxugar payload e estado reativo do scanner**
  - Substituído `images: string[]` por `pageCount: number` em `ChapterInfo` (`src/types/doujinshi.ts`) e no payload `ChapterInfo` / `DoujinshiInfo` retornado pelo Rust, removendo a coleta e ordenação de nomes de páginas individuais no scanner.
- [x] **Resolver permissões de `fs:scope` para leitura/escrita de `ComicInfo.xml`**
  - Implementados os comandos Rust dedicados `read_comic_info` e `write_comic_info` em `src-tauri/src/commands.rs` (com validação de nome `ComicInfo.xml` case-insensitive) e migrada a leitura/escrita em `src/components/ComicInfoForm.vue` para `invoke`.
  - Removido `tauri-plugin-fs` de `src-tauri/Cargo.toml` e `src-tauri/src/lib.rs`, bem como as permissões `fs:*` e `fs:scope` de `src-tauri/capabilities/default.json`.
- [x] **Atualizar composables e testes**
  - Atualizado `src/composables/useDirectoryScan.ts` para usar `scan_library` e `scan_doujinshi` via `invoke`.
  - Atualizados `src/components/LibraryScanner.spec.ts` e `src/components/ComicInfoForm.spec.ts` para os novos comandos e payload, além de adicionado `src/composables/useDirectoryScan.spec.ts` cobrindo scan, estados vazio/erro, `refreshDirectory` e `refreshDoujinshi`.

### Critérios de Verificação

- `cargo test --manifest-path src-tauri/Cargo.toml` (49 testes passando, 6 benchmarks `#[ignore]`), `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`, `npm test` (11 arquivos, 101 testes passando) e `npm run build` concluídos sem erros ou avisos.
- Teste manual abrindo uma biblioteca em diretório fora de `Documents`/`Downloads`/`Desktop`, fechando e reabrindo o app *(validação pendente em execução manual pelo usuário)*.

---

## Fase 5 — Produtividade, UX e Otimização de Rede/Bundle *(Concluída em 2026-11-23)*

**Objetivo:** Melhorar o fluxo de trabalho em bibliotecas grandes, reduzir latência na mesclagem de links secundários e enxugar o bundle de fontes.

### Tarefas

- [x] **Batch de requisições E-Hentai em Secondary Links**
  - Atualizado `src/services/api.ts` com `requestMetadataBatch` (`EHENTAI_BATCH_LIMIT = 25` pares `[gid, token]` por requisição `gdata`), mantendo `requestMetadata` como wrapper de item único e preservando erros por galeria no lote sem descartar galerias válidas.
  - Refatorado `handleSecondaryLinks` em `src/components/ComicInfoForm.vue` para agrupar e deduplicar URLs E-Hentai em lote via `requestMetadataBatch`, mantendo chamadas a `niyaniya.moe` estritamente sequenciais para respeitar o rate limit.
- [x] **Busca e filtros na lista de doujinshis**
  - Adicionados `searchQuery`, `activeFilter` (`'all' | 'no-xml' | 'no-cover'`) e `clearFilters` em `src/composables/useDirectoryScan.ts`, preservando filtros em revalidações/rescans do mesmo diretório e resetando ao trocar de diretório.
  - Adicionados campo de busca por nome, filtros rápidos (*All*, *No XML*, *No Cover* com contadores), contador `Showing N` e estado vazio com botão *Clear filters* em `src/components/LibraryScanner.vue`.
  - Avaliada a virtualização da lista e aplicada otimização nativa CSS (`content-visibility: auto; contain-intrinsic-size: auto 66px;`) em `.row-card` (`src/index.pcss`), evitando dependências extras no Vue 3.2/Vite 3 e preservando busca no navegador (`Ctrl+F`) e acessibilidade por teclado.
- [x] **Reduzir subsets de fonte embutidos no bundle**
  - Substituído o import completo de `@fontsource-variable/inter` em `src/main.ts` por `src/fonts.css`, declarando apenas os `@font-face` dos subsets `latin` e `latin-ext` (eliminando `cyrillic`, `cyrillic-ext`, `greek`, `greek-ext` e `vietnamese` do build).

### Critérios de Verificação

- `npm test` (12 arquivos, 111 testes passando, incluindo `src/services/api.spec.ts`, busca/filtros em `LibraryScanner.spec.ts`/`useDirectoryScan.spec.ts` e batching em `ComicInfoForm.spec.ts`) concluído sem falhas.
- `npm run build` (`vue-tsc --noEmit && vite build`) concluído sem erros, reduzindo os assets `.woff2` em `dist/assets/` de 7 arquivos (~213.4 KiB) para 2 arquivos (`inter-latin-wght-normal.*.woff2` e `inter-latin-ext-wght-normal.*.woff2`, ~130.2 KiB).

---

## Fase 6 — Modularização, Limpeza e Atualização da Stack *(Concluída)*

**Objetivo:** Melhorar a manutenibilidade do backend Rust, remover código/configuração morta no frontend, alinhar documentação e atualizar dependências defasadas.

### Tarefas

- [x] **Modularizar `src-tauri/src/commands.rs`**
  - Separar as ~3.800 linhas de `src-tauri/src/commands.rs` em módulos coesos (`organizer.rs`, `optimizer.rs`, `archive.rs`, `policy.rs`) e isolar os benchmarks `#[ignore]` em um módulo/arquivo próprio de testes.
- [x] **Limpeza de CSS, markup e aliases**
  - Remover `.form-section-title` não utilizada e unir os dois blocos `@layer components` em `src/index.pcss`.
  - Simplificar o grid redundante em `src/components/ComicInfoForm.vue` (`sm:grid-cols-2` onde todos os filhos usam `sm:col-span-2`).
  - Alinhar a configuração do alias `@` entre `vite.config.ts`, `tsconfig.json` e `vitest.config.ts` (ou removê-lo se não for adotado nos imports).
- [x] **Alinhar documentação e ranges de configuração**
  - Atualizar `README.md` com a versão real de Rust exigida (`1.95.0`, conforme `src-tauri/Cargo.toml`).
  - Alinhar o range mínimo de `webpMethod` entre `src-tauri/src/settings.rs` (`0..=6`) e `src/composables/useSettings.ts` (`4..=6`).
- [x] **Atualizar dependências frontend**
  - Atualizar `package.json`: `vue` (3.5.x), `vite` (5/6), `vitest` (2/3), `typescript` (5.x), `vue-tsc` (2.x) e `jsdom`.
  - Reavaliar e remover/simplificar o workaround de `localStorage` em `test-setup.ts` após a atualização do `vitest`/`jsdom`.

### Critérios de Verificação

- `cargo test --manifest-path src-tauri/Cargo.toml` e `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets` passam limpos.
- `npm test` e `npm run build` passam sem warnings de `localStorage` ou regressões de tipagem.
