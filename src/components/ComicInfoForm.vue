<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import type { TachiyomiEntry } from '../types/tachiyomi'
import type { SeriesInfo } from '../types/series'
import {
  fetchMainstreamMetadataById,
  fetchMainstreamMetadataByUrl,
  searchMainstreamMetadata
} from '../services/metadataProviders'
import type {
  MainstreamProviderId,
  MainstreamSearchResult,
  NormalizedSeriesMetadata
} from '../utils/mainstreamMetadata'
import {
  fetchPluginMetadata,
  mapPluginResponse,
  matchPluginUrl,
  type PluginUrlMatch
} from '../utils/pluginMetadata'
import { useI18n } from '../composables/useI18n'
import { useModal } from '../composables/useModal'
import { usePlugins } from '../composables/usePlugins'
import { useSettings } from '../composables/useSettings'
import { useTagFilter } from '../composables/useTagFilter'
import type { MessageKey } from '../i18n/en'
import ModalDialog from './ModalDialog.vue'
import ViewTagsModal from './ViewTagsModal.vue'
import FormRow from './FormRow.vue'
import {
  COMIC_INFO_FILE_NAME,
  DEFAULT_STATUS,
  TACHIYOMI_STATUSES,
  buildComicInfoXml,
  mergeList,
  parseComicInfoXml,
  splitList,
  validateComicInfoEntry
} from '../utils/comicInfo'

const props = defineProps<{
  series?: SeriesInfo | null
}>()

const emit = defineEmits<{
  (e: 'back'): void
  (e: 'saved'): void
}>()

const { t } = useI18n()
const { settings, loadSettings } = useSettings()
const { enabledPlugins, activeTagRules } = usePlugins()
const { unknownTags, filterTags, clearUnknown } = useTagFilter()
const { isOpen, options, showModal, handleConfirm, handleCancel } = useModal()

const LAST_FILE_KEY = 'currentFile'

const statusOptions = TACHIYOMI_STATUSES
const originalFilePath = ref('')
const seriesName = ref('')
const lastFile = ref('')
const secondaryLinks = ref('')
const showViewTags = ref(false)

const searchProvider = ref<MainstreamProviderId>('anilist')
const searchQuery = ref('')
const searchResults = ref<MainstreamSearchResult[]>([])
const isSearching = ref(false)

const isExtracting = ref(false)
const isMerging = ref(false)
const isSaving = ref(false)
const isBusy = computed(
  () => isExtracting.value || isMerging.value || isSaving.value || isSearching.value
)

/** Keys of `TachiyomiEntry` this form edits with a plain text control. */
type TextKey = 'title' | 'artists' | 'groups' | 'parodies' | 'characters' | 'languages'

interface TextField {
  id: string
  labelKey: MessageKey
  key: TextKey
  /** Trims the value as it is typed, for the fields where a stray space matters. */
  trim?: boolean
}

const leadingFields: TextField[] = [
  { id: 'title', labelKey: 'form.field.title', key: 'title', trim: true },
  { id: 'artists', labelKey: 'form.field.artists', key: 'artists', trim: true },
  { id: 'groups', labelKey: 'form.field.groups', key: 'groups', trim: true },
  { id: 'parodies', labelKey: 'form.field.parodies', key: 'parodies', trim: true },
  { id: 'characters', labelKey: 'form.field.characters', key: 'characters' }
]

const trailingFields: TextField[] = [
  { id: 'languages-input', labelKey: 'form.field.languages', key: 'languages' }
]

function createEmptyEntry(): TachiyomiEntry {
  return {
    title: '',
    summary: '',
    artists: '',
    groups: '',
    parodies: 'original',
    characters: '',
    url: '',
    tags: '',
    languages: 'english',
    pages: '',
    status: DEFAULT_STATUS
  }
}

const entry = reactive<TachiyomiEntry>(createEmptyEntry())

function bindText(key: TextKey, trim: boolean) {
  return {
    value: entry[key],
    onInput: (event: Event) => {
      const raw = (event.target as HTMLInputElement).value
      entry[key] = trim ? raw.trim() : raw
    }
  }
}

function resetEntry() {
  Object.assign(entry, createEmptyEntry())
  secondaryLinks.value = ''
  searchResults.value = []
  clearUnknown()
}

function handleClean() {
  if (isBusy.value) return
  const totalPages = props.series?.totalPages
  resetEntry()
  entry.pages = totalPages ? String(totalPages) : ''
}

function currentTags(): string[] {
  return splitList(entry.tags)
}

function applyTagFilter(): string[] {
  const { kept, unknown } = filterTags(currentTags(), activeTagRules.value)
  entry.tags = kept.join(', ')
  return unknown
}

async function reportUnknownTags(unknown: string[]): Promise<void> {
  if (unknown.length === 0) return

  await showModal({
    title: t('form.modal.unknownTagsTitle'),
    message: t('form.modal.unknownTagsBody', { tags: unknown.join(', ') })
  })
}

function applyNormalizedMetadata(meta: NormalizedSeriesMetadata) {
  if (meta.title) entry.title = meta.title
  if (meta.summary) entry.summary = meta.summary
  if (meta.artists.length > 0) entry.artists = meta.artists.join(', ')
  if (meta.groups.length > 0) entry.groups = meta.groups.join(', ')
  if (meta.parodies.length > 0) entry.parodies = meta.parodies.join(', ')
  if (meta.characters.length > 0) entry.characters = meta.characters.join(', ')
  if (meta.tags.length > 0) entry.tags = meta.tags.join(', ')
  if (meta.languages.length > 0) entry.languages = meta.languages.join(', ')
  if (meta.status && meta.status !== 'Unknown') entry.status = meta.status
  if (meta.url) entry.url = meta.url
}

async function handleSubmit() {
  if (isBusy.value) return

  await reportUnknownTags(applyTagFilter())

  const validationError = validateComicInfoEntry(entry)
  if (validationError) {
    await showModal({ title: t('form.modal.invalidDataTitle'), message: validationError })
    return
  }

  const savePath = originalFilePath.value
  if (!savePath && !props.series) {
    await showModal({ title: t('common.error'), message: t('form.modal.noSeriesSelected') })
    return
  }

  isSaving.value = true
  try {
    const xml = buildComicInfoXml(entry)
    let savedMessage = t('form.modal.savedBody', { path: savePath })

    if (props.series) {
      const target = settings.value?.metadataTarget ?? 'mihon'
      const result = await invoke<{
        wroteSeriesXml: boolean
        seriesXmlPath: string | null
        updatedCbzCount: number
        failedCbz: string[]
      }>('write_series_metadata', {
        seriesPath: props.series.path,
        content: xml,
        target
      })

      if (result.updatedCbzCount > 0) {
        savedMessage = t('form.modal.savedWithCbz', {
          xml: result.wroteSeriesXml ? (result.seriesXmlPath ?? savePath) : '—',
          cbz: result.updatedCbzCount
        })
      } else {
        savedMessage = t('form.modal.savedBody', {
          path: result.seriesXmlPath ?? savePath
        })
      }
    } else {
      await invoke('write_comic_info', {
        path: savePath,
        content: xml
      })
    }

    localStorage.setItem(LAST_FILE_KEY, entry.title)
    lastFile.value = entry.title
    await showModal({
      title: t('common.success'),
      message: savedMessage
    })
    emit('saved')
    resetEntry()
  } catch (err) {
    console.error('Error saving the ComicInfo.xml file:', err)
    await showModal({ title: t('common.error'), message: t('form.modal.saveError') })
  } finally {
    isSaving.value = false
  }
}

async function handleSearchMetadata() {
  if (isBusy.value) return
  const query = searchQuery.value.trim() || entry.title.trim() || seriesName.value.trim()
  if (!query) return
  searchQuery.value = query

  isSearching.value = true
  searchResults.value = []
  try {
    searchResults.value = await searchMainstreamMetadata(searchProvider.value, query)
    if (searchResults.value.length === 0) {
      await showModal({ title: t('form.search.label'), message: t('form.search.noResults') })
    }
  } catch (err) {
    console.error('Error searching metadata:', err)
    await showModal({ title: t('common.error'), message: t('form.search.error') })
  } finally {
    isSearching.value = false
  }
}

async function handleApplySearchResult(item: MainstreamSearchResult) {
  if (isBusy.value) return
  isExtracting.value = true
  try {
    const details = await fetchMainstreamMetadataById(item.provider, item.id)
    applyNormalizedMetadata(details)
    await reportUnknownTags(applyTagFilter())
    searchResults.value = []
  } catch (err) {
    console.error('Error fetching selected metadata:', err)
    await showModal({ title: t('common.error'), message: t('form.modal.extractError') })
  } finally {
    isExtracting.value = false
  }
}

async function handleLink() {
  if (isBusy.value) return

  const url = entry.url.trim()
  if (!url) {
    await showModal({ title: t('common.error'), message: t('form.modal.pasteUrlFirst') })
    return
  }

  isExtracting.value = true
  try {
    const mainstream = await fetchMainstreamMetadataByUrl(url)
    if (mainstream) {
      applyNormalizedMetadata(mainstream)
      await reportUnknownTags(applyTagFilter())
      return
    }

    const pluginMatch = matchPluginUrl(url, enabledPlugins.value)
    if (!pluginMatch) {
      await showModal({ title: t('common.error'), message: t('form.modal.unsupportedUrl') })
      return
    }

    const rawItems = await fetchPluginMetadata(
      pluginMatch.plugin.manifest.id,
      pluginMatch.provider.id,
      [pluginMatch.captures]
    )
    const first = rawItems[0]
    if (!first) {
      throw new Error('Plugin returned empty metadata.')
    }

    const mapped = mapPluginResponse(first, pluginMatch.provider, url)
    applyNormalizedMetadata(mapped)
    await reportUnknownTags(applyTagFilter())
  } catch (err) {
    console.error('Error fetching metadata from URL:', err)
    await showModal({ title: t('common.error'), message: t('form.modal.extractError') })
  } finally {
    isExtracting.value = false
  }
}

type MergeKey = 'artists' | 'groups' | 'parodies' | 'characters' | 'tags'
type LinkMetadata = Record<MergeKey, string[]>

const MERGE_KEYS: readonly MergeKey[] = ['artists', 'groups', 'parodies', 'characters', 'tags']

function stripDefaultParody(parodies: string, incoming: readonly string[]): string {
  const hasNamedParody = incoming.some(value => value.trim().toLowerCase() !== 'original')
  if (!hasNamedParody) return parodies

  return splitList(parodies)
    .filter(value => value.toLowerCase() !== 'original')
    .join(', ')
}

function mergeMetadataIntoEntry(metadata: LinkMetadata) {
  for (const key of MERGE_KEYS) {
    const current = key === 'parodies'
      ? stripDefaultParody(entry.parodies, metadata.parodies)
      : entry[key]

    entry[key] = mergeList(current, metadata[key])
  }
}

async function handleSecondaryLinks() {
  if (isBusy.value) return

  if (!secondaryLinks.value.trim()) {
    await showModal({ title: t('common.error'), message: t('form.modal.pasteSecondaryFirst') })
    return
  }

  const links = secondaryLinks.value
    .split('\n')
    .map(link => link.trim())
    .filter(link => link.length > 0)

  if (links.length === 0) return

  isMerging.value = true
  let mergedLinks = 0

  try {
    const mainstreamLinks: string[] = []
    const pluginBatches = new Map<
      string,
      { match: PluginUrlMatch; capturesList: string[][]; seen: Set<string> }
    >()

    for (const link of links) {
      const pluginMatch = matchPluginUrl(link, enabledPlugins.value)
      if (pluginMatch) {
        const batchKey = `${pluginMatch.plugin.manifest.id}:${pluginMatch.provider.id}`
        let bucket = pluginBatches.get(batchKey)
        if (!bucket) {
          bucket = { match: pluginMatch, capturesList: [], seen: new Set() }
          pluginBatches.set(batchKey, bucket)
        }
        const dedupeKey = pluginMatch.captures.join(':')
        if (!bucket.seen.has(dedupeKey)) {
          bucket.seen.add(dedupeKey)
          bucket.capturesList.push(pluginMatch.captures)
        }
        continue
      }

      mainstreamLinks.push(link)
    }

    for (const link of mainstreamLinks) {
      try {
        const meta = await fetchMainstreamMetadataByUrl(link)
        if (meta) {
          mergeMetadataIntoEntry(meta)
          mergedLinks += 1
        }
      } catch (err) {
        console.error('Error merging mainstream link:', err)
      }
    }

    for (const bucket of pluginBatches.values()) {
      try {
        const rawItems = await fetchPluginMetadata(
          bucket.match.plugin.manifest.id,
          bucket.match.provider.id,
          bucket.capturesList
        )
        for (const item of rawItems) {
          try {
            const mapped = mapPluginResponse(item, bucket.match.provider)
            mergeMetadataIntoEntry(mapped)
            mergedLinks += 1
          } catch (itemErr) {
            console.warn('Skipped plugin item:', itemErr)
          }
        }
      } catch (err) {
        console.error('Error processing plugin batch:', err)
      }
    }
  } finally {
    isMerging.value = false
  }

  if (mergedLinks === 0) {
    await showModal({ title: t('common.error'), message: t('form.modal.noSecondaryRead') })
    return
  }

  await reportUnknownTags(applyTagFilter())

  await showModal({
    title: t('common.success'),
    message: t('form.modal.mergedCount', { count: mergedLinks })
  })
}

function handleOpenViewTags() {
  if (isBusy.value) return
  if (activeTagRules.value) {
    applyTagFilter()
  }
  showViewTags.value = true
}

function handleRemoveTag(tagToRemove: string) {
  const next = currentTags().filter(tag => tag.toLowerCase() !== tagToRemove.toLowerCase())
  entry.tags = next.join(', ')
}

watch(() => props.series, async (series) => {
  if (!series) return

  resetEntry()
  originalFilePath.value = `${series.path}/${COMIC_INFO_FILE_NAME}`
  seriesName.value = series.name
  searchQuery.value = series.name
  entry.pages = String(series.totalPages)

  if (!series.hasExistingXml || !series.existingXmlPath) return

  try {
    const content = await invoke<string>('read_comic_info', { path: series.existingXmlPath })
    const parsed = parseComicInfoXml(content)

    if (!parsed) {
      console.warn(`Could not parse the existing ${COMIC_INFO_FILE_NAME} of ${series.name}`)
      return
    }

    const take = <K extends keyof TachiyomiEntry>(key: K) => {
      const value = parsed[key]
      if (value) entry[key] = value as TachiyomiEntry[K]
    }

    take('title')
    take('summary')
    take('artists')
    take('groups')
    take('url')
    take('status')
    take('parodies')
    take('characters')
    take('tags')
    take('languages')
    take('pages')
    if (parsed.title) searchQuery.value = parsed.title
  } catch (err) {
    console.error('Error reading the existing ComicInfo.xml:', err)
  }
}, { immediate: true })

onMounted(async () => {
  lastFile.value = localStorage.getItem(LAST_FILE_KEY) ?? 'N/A'
  if (!settings.value) {
    try {
      await loadSettings()
    } catch {
      // Ignore settings load error
    }
  }
})
</script>

<template>
  <section class="panel p-4 fade-in">
    <form
      class="grid grid-cols-1 gap-3 md:grid-cols-2"
      autocomplete="off"
      @submit.prevent="handleSubmit"
    >
      <!-- Back to the list, with the centred title of the entry being edited -->
      <div v-if="series" class="flex items-center gap-3 md:col-span-2 pb-2">
        <button type="button" class="btn btn-ghost btn-sm shrink-0" :disabled="isBusy" @click="emit('back')">
          <span aria-hidden="true">&larr;</span>
          <span>{{ t('form.backToList') }}</span>
        </button>

        <h2 class="section-title min-w-0 flex-1 truncate text-center">{{ seriesName }}</h2>

        <span class="btn btn-ghost btn-sm invisible shrink-0" aria-hidden="true">
          <span aria-hidden="true">&larr;</span>
          <span>{{ t('form.backToList') }}</span>
        </span>
      </div>

      <!-- Mainstream metadata search bar -->
      <div class="panel-inset md:col-span-2 flex flex-col gap-2">
        <div class="flex flex-col sm:flex-row sm:items-center gap-2">
          <label for="metadata-search-provider" class="text-xs font-semibold text-zinc-400 shrink-0">
            {{ t('form.search.label') }}
          </label>
          <select
            id="metadata-search-provider"
            v-model="searchProvider"
            class="sm:w-36 shrink-0"
            :disabled="isBusy"
          >
            <option value="anilist" class="custom-option">AniList</option>
            <option value="mangadex" class="custom-option">MangaDex</option>
            <option value="mangaupdates" class="custom-option">MangaUpdates</option>
          </select>
          <input
            id="metadata-search-input"
            v-model="searchQuery"
            type="search"
            class="flex-1 min-w-0"
            :placeholder="t('form.search.placeholder')"
            :disabled="isBusy"
            @keydown.enter.prevent="handleSearchMetadata"
          >
          <button
            type="button"
            class="btn btn-sm btn-secondary shrink-0"
            :disabled="isBusy"
            @click="handleSearchMetadata"
          >
            {{ isSearching ? t('form.search.searching') : t('form.search.button') }}
          </button>
        </div>

        <div v-if="searchResults.length > 0" class="flex flex-col gap-1 max-h-44 overflow-y-auto pt-1">
          <button
            v-for="item in searchResults"
            :key="`${item.provider}-${item.id}`"
            type="button"
            class="flex items-center justify-between gap-2 rounded-control border border-zinc-800/80 bg-zinc-900/60 px-3 py-1.5 text-left text-xs hover:border-accent/50 hover:bg-zinc-900 cursor-pointer"
            @click="handleApplySearchResult(item)"
          >
            <div class="min-w-0 flex-1">
              <span class="font-semibold text-zinc-200">{{ item.title }}</span>
              <span v-if="item.year" class="ml-2 font-mono text-zinc-500">({{ item.year }})</span>
              <span v-if="item.subtitle" class="ml-2 text-zinc-400 truncate">{{ item.subtitle }}</span>
            </div>
            <span class="badge border-accent/40 bg-accent/10 text-accent-soft shrink-0">
              {{ t('form.search.apply') }}
            </span>
          </button>
        </div>
      </div>

      <!-- Left column: what the entry is about, then how it was published -->
      <div class="flex flex-col gap-6">
        <div class="form-section">
          <div class="flex flex-col gap-3">
            <FormRow
              v-for="field in leadingFields"
              :key="field.id"
              :label="t(field.labelKey)"
              :for-id="field.id"
            >
              <input :id="field.id" type="text" v-bind="bindText(field.key, field.trim === true)" />
            </FormRow>

            <FormRow :label="t('form.field.summary')" for-id="summary-input">
              <textarea
                id="summary-input"
                v-model="entry.summary"
                rows="3"
                class="resize-y"
                :placeholder="t('form.summaryPlaceholder')"
              ></textarea>
            </FormRow>
          </div>
        </div>

        <!-- Publication data: the short fields share one row -->
        <div class="form-section">
          <div class="grid grid-cols-2 gap-3 sm:grid-cols-3">
            <FormRow
              v-for="field in trailingFields"
              :key="field.id"
              :label="t(field.labelKey)"
              :for-id="field.id"
            >
              <input :id="field.id" type="text" v-bind="bindText(field.key, false)" />
            </FormRow>

            <FormRow :label="t('form.field.pages')" for-id="pages-input">
              <input id="pages-input" type="text" v-model="entry.pages" :readonly="series !== null" />
            </FormRow>

            <FormRow :label="t('form.field.status')" for-id="status">
              <select id="status" v-model="entry.status">
                <option v-for="option in statusOptions" :key="option" :value="option" class="custom-option">{{ option }}</option>
              </select>
            </FormRow>
          </div>
        </div>
      </div>

      <!-- Right column: the links, then the tags they feed -->
      <div class="flex flex-col gap-6">
        <div class="form-section">
          <FormRow :label="t('form.field.url')" for-id="url-input">
            <div class="flex">
              <input
                id="url-input"
                type="text"
                v-model="entry.url"
                class="min-w-0 flex-1 rounded-r-none"
              />
              <button
                type="button"
                class="btn btn-sm btn-secondary shrink-0 rounded-l-none border-l-0"
                :disabled="isBusy"
                @click="handleLink"
              >
                {{ isExtracting ? t('form.extracting') : t('form.extractData') }}
              </button>
            </div>
          </FormRow>

          <FormRow :label="t('form.field.secondaryLinks')" for-id="secondary-links">
            <textarea
              id="secondary-links"
              v-model="secondaryLinks"
              class="resize-y custom-text-area"
              :placeholder="t('form.secondaryLinksPlaceholder')"
            ></textarea>

            <template #action>
              <button
                type="button"
                class="btn btn-sm btn-secondary"
                :disabled="isBusy"
                @click="handleSecondaryLinks"
              >
                {{ isMerging ? t('form.merging') : t('form.mergeData') }}
              </button>
            </template>
          </FormRow>
        </div>

        <!-- Tags -->
        <div class="form-section">
          <FormRow :label="t('form.field.tags')" for-id="tags-input">
            <textarea
              id="tags-input"
              v-model="entry.tags"
              class="resize-y custom-text-area"
              :placeholder="t('form.tagsPlaceholder')"
              @input="clearUnknown"
            ></textarea>

            <template #action>
              <button
                type="button"
                class="btn btn-sm btn-secondary"
                :disabled="isBusy"
                @click="handleOpenViewTags"
              >
                {{ t('form.viewTags') }}
              </button>
            </template>
          </FormRow>

          <p v-if="unknownTags.length > 0" class="break-words text-sm text-amber-300">
            {{ t('form.unknownTagsBanner', { tags: unknownTags.join(', ') }) }}
          </p>
        </div>
      </div>

      <div class="flex items-center justify-between gap-4 border-t border-zinc-800/60 pt-6 md:col-span-2">
        <p class="truncate text-sm text-zinc-500">
          {{ t('form.lastFileSaved') }} <span class="font-mono text-zinc-400">{{ lastFile }}</span>
        </p>
        <div class="flex shrink-0 items-center gap-2">
          <button type="button" class="btn" :disabled="isBusy" @click="handleClean">{{ t('form.clear') }}</button>
          <button type="submit" class="btn btn-primary" :disabled="isBusy">
            {{ isSaving ? t('form.saving') : t('form.generate') }}
          </button>
        </div>
      </div>
    </form>
  </section>

  <ViewTagsModal
    v-if="showViewTags"
    :tags="currentTags()"
    :unknown-tags="unknownTags"
    @remove-tag="handleRemoveTag"
    @close="showViewTags = false"
  />

  <ModalDialog
    v-if="isOpen"
    :title="options.title"
    :message="options.message"
    :confirm-text="options.confirmText"
    :show-cancel="options.showCancel"
    :cancel-text="options.cancelText"
    @confirm="handleConfirm"
    @cancel="handleCancel"
  />
</template>
