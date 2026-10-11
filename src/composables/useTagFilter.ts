import { ref } from 'vue'
import validTagsRaw from '../assets/valid_tags.txt?raw'
import tagSubstitutionsRaw from '../assets/tag_substitutions.json'
import invalidTagsRaw from '../assets/invalid_tags.txt?raw'

interface SubstitutionFile {
  substitutions: [string, string][]
}

function sanitizeLine(line: string): string {
  return line.trim().toLowerCase()
}

// Static parsing of the data bundled with the app.
const validTags = (() => {
  const lines = validTagsRaw.split('\n').map(sanitizeLine)
  return new Set(lines.filter(line => line.length > 0))
})()

const substitutionMap = (() => {
  const raw = tagSubstitutionsRaw as SubstitutionFile
  const map = new Map<string, string>()
  for (const [original, replacement] of raw.substitutions) {
    map.set(original.toLowerCase(), replacement)
  }
  return map
})()

const invalidTags = (() => {
  const lines = invalidTagsRaw.split('\n').map(sanitizeLine)
  return new Set(lines.filter(line => line.length > 0))
})()

export interface TagFilterResult {
  kept: string[]
  unknown: string[]
}

/**
 * Keeps only the tags Mihon is able to display:
 * 1. tags present in `valid_tags.txt` are kept as they are;
 * 2. tags present in `tag_substitutions.json` are replaced by their equivalent;
 * 3. tags listed in `invalid_tags.txt` are dropped silently;
 * 4. anything else is reported back as unknown.
 */
export function filterTags(tagsInput: string[]): TagFilterResult {
  const kept: string[] = []
  const unknown: string[] = []

  for (const rawTag of tagsInput) {
    const tag = rawTag.trim()
    if (!tag) continue

    const tagLower = tag.toLowerCase()

    if (validTags.has(tagLower)) {
      kept.push(tagLower)
      continue
    }

    const substitution = substitutionMap.get(tagLower)
    if (substitution) {
      kept.push(substitution)
      continue
    }

    if (invalidTags.has(tagLower)) continue

    unknown.push(tag)
  }

  return {
    kept: Array.from(new Set(kept)).sort(),
    unknown: Array.from(new Set(unknown))
  }
}

/**
 * Exposes the tag filter to the components. The unknown tags are kept in a ref
 * so the editor can display them after a filter run.
 */
export function useTagFilter() {
  const unknownTags = ref<string[]>([])

  function run(tagsInput: string[]): TagFilterResult {
    const result = filterTags(tagsInput)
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