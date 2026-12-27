# Commit Conventions

Use **Conventional Commits** in English:

```text
<type>(<scope>): <imperative summary>
```

## Types
- `feat`: new user-facing feature or command
- `fix`: bug fix
- `refactor`: structural code change without behavior change
- `test`: adding or updating tests
- `docs`: README, roadmap, license, or documentation updates
- `chore`: build, dependencies, CI, or `.agents/` config updates

## PageVault Scopes
`scanner`, `organizer`, `extractor`, `duplicates`, `optimizer`, `metadata`, `plugins`, `i18n`, `ui`, `ci`, `roadmap`

## Examples
- `refactor(backend): reconnect modular rust commands and multi-codec settings`
- `feat(extractor): add zip/cbz extraction with zip-slip guard and trash option`
- `feat(duplicates): port perceptual hash finder to parallel rust module`
- `chore(license): switch project license to GPL-3.0 and add third-party notices`
