import { describe, expect, it } from 'vitest'
import { filterTags } from './useTagFilter'
import validTagsRaw from '../assets/valid_tags.txt?raw'
import tagSubstitutionsRaw from '../assets/tag_substitutions.json'

interface SubstitutionFile {
  substitutions: [string, string][]
}

describe('filterTags', () => {
  it('keeps valid tags lowercase and sorted', () => {
    expect(filterTags(['Group', 'ahegao']).kept).toEqual(['ahegao', 'group'])
  })

  it('applies the substitutions', () => {
    expect(filterTags(['busty']).kept).toEqual(['big breasts'])
    expect(filterTags(['over-eye bangs']).kept).toEqual(['eye-covering bang'])
  })

  it('drops the known invalid tags', () => {
    const result = filterTags(['tsundere', 'socks'])

    expect(result.kept).toEqual([])
    expect(result.unknown).toEqual([])
  })

  it('reports the unknown tags without losing their original casing', () => {
    const result = filterTags(['Totally Not A Tag'])

    expect(result.kept).toEqual([])
    expect(result.unknown).toEqual(['Totally Not A Tag'])
  })

  it('deduplicates the kept tags', () => {
    expect(filterTags(['ahegao', 'Ahegao', ' ahegao ']).kept).toEqual(['ahegao'])
  })

  it('ignores empty entries', () => {
    expect(filterTags(['', '   ', 'ahegao']).kept).toEqual(['ahegao'])
  })
})

// The substitution table is curated by hand: every target must be a tag Mihon
// is able to display, otherwise the tag would be silently dropped.
describe('tag_substitutions.json', () => {
  it('only points to valid tags', () => {
    const validTags = new Set(
      validTagsRaw
        .split('\n')
        .map(line => line.trim().toLowerCase())
        .filter(line => line.length > 0)
    )

    const { substitutions } = tagSubstitutionsRaw as SubstitutionFile
    const missing = substitutions
      .map(([, target]) => target.toLowerCase())
      .filter(target => !validTags.has(target))

    expect(missing).toEqual([])
  })
})