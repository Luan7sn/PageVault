# Roadmap — Mihon Manager

Este roadmap organiza as correções, otimizações de performance, suporte a novos codecs (AVIF e JPEG XL), melhorias de UX e refatorações identificadas na análise do projeto em **6 fases incrementais**. A ordem prioriza primeiro a estabilidade e correção de bugs, seguida pela otimização do pipeline WebP, adição de novos codecs com seletor de formato, resolução estrutural de IPC/permissões, produtividade na interface e, por fim, modularização e atualização da stack.

> **Histórico:** As fases já concluídas (**Fases 1, 2, 3, 4 e 5**) foram arquivadas em [roadmap-archive.md](roadmap-archive.md).

## Visão Geral das Fases

| Fase | Foco | Prioridade | Status | Impacto Principal |
|---|---|---|---|---|
| **Fase 1** | Estabilização, Bugs Críticos e Acessibilidade | Alta | Concluída (arquivada) | Corrige teste quebrado, falhas cross-drive, ordenação de capa e proteção contra cliques duplicados |
| **Fase 2** | Pipeline Rust, Melhorias WebP e Controle de Execução | Alta | Concluída (arquivada) | Reduz alocações/I/O, adiciona melhorias de compressão WebP, cancelamento seguro e guard de concorrência |
| **Fase 3** | Suporte Multi-Codec (AVIF + JPEG XL) e Seletor | Alta | Concluída (arquivada) | Adiciona AVIF (`ravif`), JXL (`cjxl.exe` sidecar) e seletor de formato nas opções de otimização |
| **Fase 4** | Migração do Scanner e FS para Rust | Média-Alta | Concluída (arquivada) | Elimina gargalo de IPC no scan e resolve erros de `fs:scope` fora de Documents/Downloads/Desktop |
| **Fase 5** | Produtividade, UX e Otimização de Rede/Bundle | Média | Concluída (arquivada) | Batch de links E-Hentai, busca/filtros na biblioteca e redução dos assets de fonte |
| **Fase 6** | Modularização, Limpeza e Atualização da Stack | Baixa-Média | Concluída | Divide `commands.rs`, limpa CSS/configs duplicados e atualiza Vue/Vite/Vitest/TypeScript |

---

## Fase 6 — Modularização, Limpeza e Atualização da Stack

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
