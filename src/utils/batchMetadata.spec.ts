import { describe, expect, it } from 'vitest'
import { applyBatchPatch, createEmptyBatchPatch } from './batchMetadata'
import type { TachiyomiEntry } from '../types/tachiyomi'

const baseEntry: TachiyomiEntry = {
  title: 'Berserk',
  summary: 'Dark fantasy.',
  artists: 'Kentaro Miura',
  groups: '',
  parodies: 'original',
  characters: '',
  url: 'https://anilist.co/manga/30002',
  tags: 'Action, Dark Fantasy, Horror',
  languages: 'japanese',
  pages: '100',
  status: 'Ongoing'
}

describe('batchMetadata', () => {
  it('preserves all fields when patch is empty', () => {
    expect(applyBatchPatch(baseEntry, createEmptyBatchPatch())).toEqual(baseEntry)
  })

  it('supports append, replace, and remove modes without clobbering untouched fields', () => {
    const patched = applyBatchPatch(baseEntry, {
      artistsMode: 'append',
      artists: 'Studio Gaga',
      languagesMode: 'replace',
      languages: 'english',
      status: 'Completed',
      tagsMode: 'remove',
      tags: 'horror'
    })

    expect(patched.title).toBe('Berserk')
    expect(patched.summary).toBe('Dark fantasy.')
    expect(patched.artists).toBe('Kentaro Miura, Studio Gaga')
    expect(patched.languages).toBe('english')
    expect(patched.status).toBe('Completed')
    expect(patched.tags).toBe('Action, Dark Fantasy')
  })
})
