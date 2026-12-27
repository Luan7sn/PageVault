import type { TachiyomiEntry, TachiyomiStatus } from '../types/tachiyomi'
import { mergeList, splitList } from './comicInfo'

export type BatchListMode = 'none' | 'append' | 'replace'
export type BatchTagsMode = 'none' | 'append' | 'replace' | 'remove'

export interface BatchMetadataPatch {
  artistsMode: BatchListMode
  artists: string
  languagesMode: BatchListMode
  languages: string
  status: TachiyomiStatus | ''
  tagsMode: BatchTagsMode
  tags: string
}

export function createEmptyBatchPatch(): BatchMetadataPatch {
  return {
    artistsMode: 'none',
    artists: '',
    languagesMode: 'none',
    languages: '',
    status: '',
    tagsMode: 'none',
    tags: ''
  }
}

function applyListField(current: string, incoming: string, mode: BatchListMode): string {
  if (mode === 'none') return current
  if (mode === 'replace') return splitList(incoming).join(', ')
  return mergeList(current, splitList(incoming))
}

function applyTagsField(current: string, incoming: string, mode: BatchTagsMode): string {
  if (mode === 'none') return current
  if (mode === 'replace') return splitList(incoming).join(', ')
  if (mode === 'append') return mergeList(current, splitList(incoming))

  const removeSet = new Set(splitList(incoming).map(item => item.toLowerCase()))
  return splitList(current)
    .filter(item => !removeSet.has(item.toLowerCase()))
    .join(', ')
}

export function applyBatchPatch(
  entry: TachiyomiEntry,
  patch: BatchMetadataPatch
): TachiyomiEntry {
  return {
    ...entry,
    artists: applyListField(entry.artists, patch.artists, patch.artistsMode),
    languages: applyListField(entry.languages, patch.languages, patch.languagesMode),
    status: patch.status ? patch.status : entry.status,
    tags: applyTagsField(entry.tags, patch.tags, patch.tagsMode)
  }
}
