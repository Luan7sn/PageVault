import { describe, expect, it } from 'vitest'
import { filterTags } from './useTagFilter'
import validTagsRaw from '../../pagevault-plugins/nsfw-metadata/valid_tags.txt?raw'
import invalidTagsRaw from '../../pagevault-plugins/nsfw-metadata/invalid_tags.txt?raw'
import tagSubstitutionsRaw from '../../pagevault-plugins/nsfw-metadata/tag_substitutions.json'
import type { LoadedTagRules } from '../utils/pluginMetadata'

interface SubstitutionFile {
  substitutions: [string, string][]
}

const pluginRules: LoadedTagRules = {
  validTags: validTagsRaw
    .split('\n')
    .map(l => l.trim().toLowerCase())
    .filter(Boolean),
  invalidTags: invalidTagsRaw
    .split('\n')
    .map(l => l.trim().toLowerCase())
    .filter(Boolean),
  substitutions: (tagSubstitutionsRaw as SubstitutionFile).substitutions
}

describe('filterTags', () => {
  it('passes through mainstream tags sorted & deduplicated when no plugin rules are active', () => {
    const result = filterTags(['Dark Fantasy', 'Action', 'action', ' Slice of Life ', ''])
    expect(result.kept).toEqual(['Action', 'Dark Fantasy', 'Slice of Life'])
    expect(result.unknown).toEqual([])
  })

  it('applies valid, substitution, invalid, and unknown rules when plugin rules are provided', () => {
    expect(filterTags(['Group', 'ahegao'], pluginRules).kept).toEqual(['ahegao', 'group'])
    expect(filterTags(['busty'], pluginRules).kept).toEqual(['big breasts'])

    const dropped = filterTags(['tsundere', 'socks'], pluginRules)
    expect(dropped.kept).toEqual([])
    expect(dropped.unknown).toEqual([])

    const unknown = filterTags(['Totally Not A Tag'], pluginRules)
    expect(unknown.kept).toEqual([])
    expect(unknown.unknown).toEqual(['Totally Not A Tag'])
  })
})

describe('pagevault-plugins/nsfw-metadata tag_substitutions.json', () => {
  it('only points to valid tags', () => {
    const validSet = new Set(pluginRules.validTags)
    const missing = pluginRules.substitutions
      .map(([, target]) => target.toLowerCase())
      .filter(target => !validSet.has(target))

    expect(missing).toEqual([])
  })
})
