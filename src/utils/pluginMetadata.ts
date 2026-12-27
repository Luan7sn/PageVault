import { invoke } from '@tauri-apps/api/core'
import { decodeHtmlEntities, type NormalizedSeriesMetadata } from './mainstreamMetadata'
import type { TachiyomiStatus } from '../types/tachiyomi'

export interface PluginMappingSpec {
  title?: string
  fallbackTitle?: string
  cleanDecoratedTitle?: boolean
  errorField?: string
  summary?: string
  status?: string
  categoryLanguageField?: string
  categoryLanguageMap?: Record<string, string>
  tagsFormat?: 'colon-namespace' | 'numeric-namespace-objects' | 'string-array'
  tagsField?: string
  tagNameField?: string
  tagNamespaceField?: string
  defaultNamespace?: number
  namespaceMap?: Record<string, string>
  allowedLanguages?: string[]
}

export interface PluginProvider {
  id: string
  name: string
  hosts: string[]
  urlPattern: string
  mapping: PluginMappingSpec
}

export interface PluginTagRulesSpec {
  validTagsFile?: string
  invalidTagsFile?: string
  substitutionsFile?: string
}

export interface PluginManifest {
  id: string
  name: string
  version: string
  description: string
  category: string
  providers: PluginProvider[]
  tagRules?: PluginTagRulesSpec | null
}

export interface LoadedTagRules {
  validTags: string[]
  invalidTags: string[]
  substitutions: [string, string][]
}

export interface LoadedPlugin {
  manifest: PluginManifest
  tagRules: LoadedTagRules | null
  pluginDir: string
}

export interface PluginsState {
  pluginsDir: string
  plugins: LoadedPlugin[]
}

export interface PluginUrlMatch {
  plugin: LoadedPlugin
  provider: PluginProvider
  captures: string[]
}

function hostnameOf(rawUrl: string): string {
  try {
    return new URL(rawUrl).hostname.toLowerCase()
  } catch {
    return ''
  }
}

export function matchPluginUrl(
  rawUrl: string,
  enabledPlugins: readonly LoadedPlugin[]
): PluginUrlMatch | null {
  const host = hostnameOf(rawUrl)
  if (!host) return null

  for (const plugin of enabledPlugins) {
    for (const provider of plugin.manifest.providers) {
      const hostMatches =
        provider.hosts.length === 0 ||
        provider.hosts.some(allowed => {
          const h = allowed.toLowerCase()
          return host === h || host.endsWith(`.${h}`)
        })
      if (!hostMatches) continue

      try {
        const regex = new RegExp(provider.urlPattern, 'i')
        const match = rawUrl.trim().match(regex)
        if (match) {
          return {
            plugin,
            provider,
            captures: match.slice(1).map(c => c ?? '')
          }
        }
      } catch {
        // Ignore invalid regex in external manifest
      }
    }
  }

  return null
}

const PREFIX_PATTERN = /^(?:\([^()]*\)|\[[^\[\]]*\])\s*/
const TRAILING_BRACKETS_PATTERN = /(?:\s*\[[^\[\]]*\])+\s*$/
const TRAILING_PARENTHESES_PATTERN = /(?:\s*\([^()]*\))+$/
const TRAILING_BRACES_PATTERN = /(?:\s*\{[^{}]*\})+\s*$/
const TITLE_SEPARATOR_PATTERN = /\s*\|\s*/

export function cleanDecoratedTitle(rawTitle: string): string {
  const raw = decodeHtmlEntities(rawTitle).trim()
  if (!raw) return ''

  let body = raw
  let prev = ''
  while (body !== prev) {
    prev = body
    body = body.replace(PREFIX_PATTERN, '').trim()
  }

  const parts = body.split(TITLE_SEPARATOR_PATTERN)
  const candidates = parts.length > 1 ? [parts[1], parts[0]] : [parts[0]]

  const stripSuffixes = (input: string): string => {
    let cur = input.trim()
    let last = ''
    while (cur !== last) {
      last = cur
      cur = cur
        .replace(TRAILING_BRACKETS_PATTERN, '')
        .replace(TRAILING_PARENTHESES_PATTERN, '')
        .replace(TRAILING_BRACES_PATTERN, '')
        .trim()
    }
    return cur
  }

  for (const candidate of candidates) {
    const cleaned = stripSuffixes(candidate)
    if (cleaned) return cleaned
  }

  return stripSuffixes(body) || raw
}

type TargetBucket = 'artists' | 'groups' | 'parodies' | 'characters' | 'tags' | 'languages'

export function mapPluginResponse(
  raw: Record<string, unknown>,
  provider: PluginProvider,
  sourceUrl = ''
): NormalizedSeriesMetadata {
  const mapping = provider.mapping
  if (mapping.errorField && typeof raw[mapping.errorField] === 'string' && raw[mapping.errorField]) {
    throw new Error(String(raw[mapping.errorField]))
  }

  const rawPrimary = mapping.title && typeof raw[mapping.title] === 'string' ? (raw[mapping.title] as string) : ''
  const rawFallback =
    mapping.fallbackTitle && typeof raw[mapping.fallbackTitle] === 'string'
      ? (raw[mapping.fallbackTitle] as string)
      : ''

  const title = mapping.cleanDecoratedTitle
    ? cleanDecoratedTitle(rawPrimary) || cleanDecoratedTitle(rawFallback)
    : decodeHtmlEntities(rawPrimary).trim() || decodeHtmlEntities(rawFallback).trim()

  const buckets: Record<TargetBucket, string[]> = {
    artists: [],
    groups: [],
    parodies: [],
    characters: [],
    tags: [],
    languages: []
  }

  const pushUnique = (bucket: TargetBucket, value: string) => {
    const decoded = decodeHtmlEntities(value).trim()
    if (decoded && !buckets[bucket].includes(decoded)) {
      buckets[bucket].push(decoded)
    }
  }

  const nsMap = mapping.namespaceMap ?? {}
  const tagsField = mapping.tagsField ?? 'tags'
  const rawTags = Array.isArray(raw[tagsField]) ? (raw[tagsField] as unknown[]) : []

  if (mapping.tagsFormat === 'colon-namespace') {
    for (const item of rawTags) {
      if (typeof item !== 'string') continue
      const idx = item.indexOf(':')
      if (idx < 0) continue
      const kind = item.slice(0, idx).trim().toLowerCase()
      const value = item.slice(idx + 1).trim()
      const target = nsMap[kind] as TargetBucket | undefined
      if (target && buckets[target]) pushUnique(target, value)
    }
  } else if (mapping.tagsFormat === 'numeric-namespace-objects') {
    const nameField = mapping.tagNameField ?? 'name'
    const nsField = mapping.tagNamespaceField ?? 'namespace'
    const defaultNs = mapping.defaultNamespace ?? 0
    for (const item of rawTags) {
      if (!item || typeof item !== 'object') continue
      const obj = item as Record<string, unknown>
      const name = typeof obj[nameField] === 'string' ? (obj[nameField] as string) : ''
      const ns = typeof obj[nsField] === 'number' ? obj[nsField] : defaultNs
      const target = nsMap[String(ns)] as TargetBucket | undefined
      if (target && buckets[target]) pushUnique(target, name)
    }
  } else if (mapping.tagsFormat === 'string-array') {
    for (const item of rawTags) {
      if (typeof item === 'string') pushUnique('tags', item)
    }
  }

  if (mapping.allowedLanguages && mapping.allowedLanguages.length > 0) {
    const allowed = new Set(mapping.allowedLanguages.map(l => l.toLowerCase()))
    buckets.languages = buckets.languages.filter(l => allowed.has(l.toLowerCase()))
  }

  if (
    buckets.languages.length === 0 &&
    mapping.categoryLanguageField &&
    typeof raw[mapping.categoryLanguageField] === 'string'
  ) {
    const cat = (raw[mapping.categoryLanguageField] as string).trim().toLowerCase()
    const mappedLang = mapping.categoryLanguageMap?.[cat]
    if (mappedLang) pushUnique('languages', mappedLang)
  }

  const summary =
    mapping.summary && typeof raw[mapping.summary] === 'string'
      ? decodeHtmlEntities(raw[mapping.summary] as string).trim()
      : ''

  return {
    provider: provider.id,
    title,
    summary,
    artists: buckets.artists,
    groups: buckets.groups,
    parodies: buckets.parodies,
    characters: buckets.characters,
    tags: buckets.tags,
    languages: buckets.languages,
    status: 'Completed' as TachiyomiStatus,
    url: sourceUrl
  }
}

export async function fetchPluginMetadata(
  pluginId: string,
  providerId: string,
  captures: string[][]
): Promise<Record<string, unknown>[]> {
  return await invoke<Record<string, unknown>[]>('fetch_plugin_metadata', {
    pluginId,
    providerId,
    captures
  })
}
