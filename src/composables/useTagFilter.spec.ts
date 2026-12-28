import { describe, expect, it } from 'vitest'
import { filterTags } from './useTagFilter'
import type { LoadedTagRules } from '../utils/pluginMetadata'

const pluginRules: LoadedTagRules = {
  validTags: ['action', 'dark fantasy', 'mecha', 'sci-fi'],
  invalidTags: ['promo', 'draft'],
  substitutions: [
    ['science fiction', 'sci-fi'],
    ['robots', 'mecha']
  ]
}

describe('filterTags', () => {
  it('passes through mainstream tags sorted & deduplicated when no plugin rules are active', () => {
    const result = filterTags(['Dark Fantasy', 'Action', 'action', ' Slice of Life ', ''])
    expect(result.kept).toEqual(['Action', 'Dark Fantasy', 'Slice of Life'])
    expect(result.unknown).toEqual([])
  })

  it('applies valid, substitution, invalid, and unknown rules when plugin rules are provided', () => {
    expect(filterTags(['Mecha', 'action'], pluginRules).kept).toEqual(['action', 'mecha'])
    expect(filterTags(['Science Fiction', 'robots'], pluginRules).kept).toEqual(['mecha', 'sci-fi'])

    const dropped = filterTags(['promo', 'Draft'], pluginRules)
    expect(dropped.kept).toEqual([])
    expect(dropped.unknown).toEqual([])

    const unknown = filterTags(['Totally Not A Tag'], pluginRules)
    expect(unknown.kept).toEqual([])
    expect(unknown.unknown).toEqual(['Totally Not A Tag'])
  })

  it('handles duplicate, padded, and mixed-case inputs cleanly when rules are active', () => {
    const result = filterTags(
      ['  ACTION  ', 'Science Fiction', 'sci-fi', 'PROMO', 'Unknown Tag', ''],
      pluginRules
    )
    expect(result.kept).toEqual(['action', 'sci-fi'])
    expect(result.unknown).toEqual(['Unknown Tag'])
  })
})
