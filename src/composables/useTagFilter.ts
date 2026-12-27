import { ref } from 'vue'
import type { LoadedTagRules } from '../utils/pluginMetadata'

export interface TagFilterResult {
  kept: string[]
  unknown: string[]
}

/**
 * Normalizes tags and optionally applies external plugin `tagRules`:
 * - When `rules` is null/empty (core neutral mode), keeps all non-empty tags
 *   deduplicated and sorted alphabetically without dropping anything.
 * - When `rules` is provided by an enabled module, applies its valid/substitution/
 *   invalid lists and reports unrecognized tags.
 */
export function filterTags(
  tagsInput: string[],
  rules?: LoadedTagRules | null
): TagFilterResult {
  if (
    !rules ||
    (rules.validTags.length === 0 &&
      rules.invalidTags.length === 0 &&
      rules.substitutions.length === 0)
  ) {
    const seen = new Set<string>()
    const kept: string[] = []
    for (const rawTag of tagsInput) {
      const trimmed = rawTag.trim()
      if (!trimmed) continue
      const key = trimmed.toLowerCase()
      if (!seen.has(key)) {
        seen.add(key)
        kept.push(trimmed)
      }
    }
    return {
      kept: kept.sort((a, b) => a.localeCompare(b, undefined, { sensitivity: 'base' })),
      unknown: []
    }
  }

  const validSet = new Set(rules.validTags.map(t => t.trim().toLowerCase()).filter(Boolean))
  const invalidSet = new Set(rules.invalidTags.map(t => t.trim().toLowerCase()).filter(Boolean))
  const subMap = new Map<string, string>()
  for (const [orig, repl] of rules.substitutions) {
    subMap.set(orig.trim().toLowerCase(), repl.trim())
  }

  const kept: string[] = []
  const unknown: string[] = []

  for (const rawTag of tagsInput) {
    const tag = rawTag.trim()
    if (!tag) continue

    const tagLower = tag.toLowerCase()

    if (validSet.has(tagLower)) {
      kept.push(tagLower)
      continue
    }

    const substitution = subMap.get(tagLower)
    if (substitution) {
      kept.push(substitution)
      continue
    }

    if (invalidSet.has(tagLower)) continue

    unknown.push(tag)
  }

  return {
    kept: Array.from(new Set(kept)).sort(),
    unknown: Array.from(new Set(unknown))
  }
}

export function useTagFilter() {
  const unknownTags = ref<string[]>([])

  function run(tagsInput: string[], rules?: LoadedTagRules | null): TagFilterResult {
    const result = filterTags(tagsInput, rules)
    unknownTags.value = result.unknown
    return result
  }

  function clearUnknown() {
    unknownTags.value = []
  }

  return {
    unknownTags,
    filterTags: run,
    clearUnknown
  }
}
