<script setup lang="ts">
import { onMounted, reactive, ref, watch } from 'vue'
import type { TachiyomiEntry } from '../types/tachiyomi'
import type { DoujinshiInfo } from '../types/doujinshi'
import { readTextFile, writeTextFile } from '@tauri-apps/plugin-fs'
import { requestMetadata, requestNiyaniyaMetadata } from '../services/api'
import { useModal } from '../composables/useModal'
import { useTagFilter } from '../composables/useTagFilter'
import ModalDialog from './ModalDialog.vue'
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
import { cleanEhentaiTitle, groupTagsByKind, mapCategoryToLanguage, parseEhentaiUrl } from '../utils/ehentai'
import { cleanNiyaniyaTitle, groupNiyaniyaTags, isNiyaniyaUrl, parseNiyaniyaUrl } from '../utils/niyaniya'

const props = defineProps<{
  doujinshi?: DoujinshiInfo | null
}>()

const emit = defineEmits<{
  (e: 'back'): void
  (e: 'saved'): void
}>()

const { unknownTags, filterTags, clearUnknown } = useTagFilter()
const { isOpen, options, showModal, handleConfirm, handleCancel } = useModal()

const LAST_FILE_KEY = 'currentFile'

const statusOptions = TACHIYOMI_STATUSES
const originalFilePath = ref('')
const doujinshiName = ref('')
const lastFile = ref('')
const secondaryLinks = ref('')

/** Keys of `TachiyomiEntry` this form edits with a plain text control. */
type TextKey = 'title' | 'artists' | 'groups' | 'parodies' | 'characters' | 'languages'

interface TextField {
  id: string
  label: string
  key: TextKey
  /** Trims the value as it is typed, for the fields where a stray space matters. */
  trim?: boolean
}

/**
 * Rows drawn above the gallery links. The order is the one the metadata is
 * read in: what the entry is about first, then who made it.
 */
const leadingFields: TextField[] = [
  { id: 'title', label: 'Title', key: 'title', trim: true },
  { id: 'artists', label: 'Artists', key: 'artists', trim: true },
  { id: 'groups', label: 'Groups', key: 'groups', trim: true },
  { id: 'parodies', label: 'Parodies', key: 'parodies', trim: true },
  { id: 'characters', label: 'Characters', key: 'characters' }
]

/** Rows drawn under the tags area. */
const trailingFields: TextField[] = [
  { id: 'languages-input', label: 'Languages', key: 'languages' }
]

function createEmptyEntry(): TachiyomiEntry {
  return {
    title: '',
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

/**
 * Binds a text field by hand instead of `v-model`, because the fields of one
 * list are not all trimmed the same way and the row markup is generated.
 */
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
  clearUnknown()
}

/**
 * Restores the defaults of every field. Nothing is written to disk, so the
 * action is always safe; the page count is kept because it comes from the scan.
 */
function handleClean() {
  const totalPages = props.doujinshi?.totalPages
  resetEntry()
  entry.pages = totalPages ? String(totalPages) : ''
}

function currentTags(): string[] {
  return splitList(entry.tags)
}

/**
 * Runs the tag filter and keeps only the tags the reader understands. Returns
 * the tags that are neither valid, substituted nor known as invalid.
 */
function applyTagFilter(): string[] {
  const { kept, unknown } = filterTags(currentTags())
  entry.tags = kept.join(', ')
  return unknown
}

async function reportUnknownTags(unknown: string[]): Promise<void> {
  if (unknown.length === 0) return

  await showModal({
    title: 'Unrecognized Tags',
    message: `The following tags were not recognized:\n\n${unknown.join(', ')}\n\nCheck if they are valid and, if not, add them to src/assets/invalid_tags.txt.`
  })
  clearUnknown()
}

async function handleSubmit() {
  await reportUnknownTags(applyTagFilter())

  const validationError = validateComicInfoEntry(entry)
  if (validationError) {
    await showModal({ title: 'Invalid Data', message: validationError })
    return
  }

  const savePath = originalFilePath.value
  if (!savePath) {
    await showModal({ title: 'Error', message: 'No file path defined. Select a doujinshi first.' })
    return
  }

  try {
    await writeTextFile(savePath, buildComicInfoXml(entry))
    localStorage.setItem(LAST_FILE_KEY, entry.title)
    lastFile.value = entry.title
    await showModal({ title: 'Success', message: `File saved successfully at:\n${savePath}` })
    emit('saved')
    resetEntry()
  } catch (err) {
    console.error('Error saving the ComicInfo.xml file:', err)
    await showModal({ title: 'Error', message: 'Error saving file. Check write permissions.' })
  }
}

/**
 * Reads the gallery the URL field points at: a niyaniya.moe link goes to its own
 * handler, anything else is treated as E-Hentai.
 */
async function handleLink() {
  const url = entry.url.trim()
  if (!url) {
    await showModal({ title: 'Error', message: 'Paste a gallery URL first.' })
    return
  }

  if (isNiyaniyaUrl(url)) {
    await handleNiyaniyaLink(url)
    return
  }

  const target = parseEhentaiUrl(url)
  if (!target) {
    await showModal({ title: 'Error', message: 'Invalid E-Hentai URL.' })
    return
  }

  try {
    const data = await requestMetadata(target.gid, target.token)

    // The translated title is preferred; the Japanese one is used when the
    // gallery only carries a single title.
    const title = cleanEhentaiTitle(data.title ?? '') || cleanEhentaiTitle(data.title_jpn ?? '')
    if (title) entry.title = title

    const grouped = groupTagsByKind(data.tags ?? [])

    if (grouped.artists.length > 0) entry.artists = grouped.artists.join(', ')
    if (grouped.groups.length > 0) entry.groups = grouped.groups.join(', ')
    if (grouped.parodies.length > 0) entry.parodies = grouped.parodies.join(', ')
    if (grouped.characters.length > 0) entry.characters = grouped.characters.join(', ')
    if (grouped.tags.length > 0) entry.tags = grouped.tags.join(', ')

    if (data.category) entry.languages = mapCategoryToLanguage(data.category)
  } catch (err) {
    console.error('Error fetching the E-Hentai metadata:', err)
    await showModal({ title: 'Error', message: 'Error fetching data from E-Hentai. Check the URL and your connection.' })
  }
}

/**
 * Fills the form from a niyaniya.moe gallery. The page count never comes from the
 * gallery — it always comes from the scanned folder — and the tags go through the
 * same filter the Tags field uses, so only what the reader displays stays.
 */
async function handleNiyaniyaLink(url: string) {
  const target = parseNiyaniyaUrl(url)
  if (!target) {
    await showModal({ title: 'Error', message: 'Invalid niyaniya.moe URL.' })
    return
  }

  try {
    const data = await requestNiyaniyaMetadata(target.id, target.key)

    const title = cleanNiyaniyaTitle(data.title ?? '')
    if (title) entry.title = title

    const grouped = groupNiyaniyaTags(data.tags ?? [])

    if (grouped.artists.length > 0) entry.artists = grouped.artists.join(', ')
    if (grouped.groups.length > 0) entry.groups = grouped.groups.join(', ')
    if (grouped.parodies.length > 0) entry.parodies = grouped.parodies.join(', ')
    if (grouped.characters.length > 0) entry.characters = grouped.characters.join(', ')
    if (grouped.languages.length > 0) entry.languages = grouped.languages.join(', ')
    if (grouped.tags.length > 0) entry.tags = grouped.tags.join(', ')

    await reportUnknownTags(applyTagFilter())
  } catch (err) {
    console.error('Error fetching the niyaniya.moe metadata:', err)
    await showModal({ title: 'Error', message: 'Error fetching data from niyaniya.moe. Check the URL and your connection.' })
  }
}

/** Fields of `TachiyomiEntry` a secondary link contributes to. */
type MergeKey = 'artists' | 'groups' | 'parodies' | 'characters' | 'tags'

type LinkMetadata = Record<MergeKey, string[]>

const MERGE_KEYS: readonly MergeKey[] = ['artists', 'groups', 'parodies', 'characters', 'tags']

/** Metadata of a gallery link, whichever of the two sources it belongs to. */
async function fetchLinkMetadata(link: string): Promise<LinkMetadata | null> {
  if (isNiyaniyaUrl(link)) {
    const target = parseNiyaniyaUrl(link)
    if (!target) return null

    const data = await requestNiyaniyaMetadata(target.id, target.key)
    return groupNiyaniyaTags(data.tags ?? [])
  }

  const target = parseEhentaiUrl(link)
  if (!target) return null

  const data = await requestMetadata(target.gid, target.token)
  return groupTagsByKind(data.tags ?? [])
}

/**
 * `original` is the field default, not a parody of a work: as soon as a secondary
 * link names an actual parody, keeping the default would be wrong. A link that
 * only contributes tags leaves the field untouched.
 */
function stripDefaultParody(parodies: string, incoming: readonly string[]): string {
  const hasNamedParody = incoming.some(value => value.trim().toLowerCase() !== 'original')
  if (!hasNamedParody) return parodies

  return splitList(parodies)
    .filter(value => value.toLowerCase() !== 'original')
    .join(', ')
}

/**
 * Merges the tags, artists, groups, parodies and characters of the secondary
 * links into the matching fields, keeping the values already there. A link that
 * cannot be read is skipped and counted out.
 */
async function handleSecondaryLinks() {
  if (!secondaryLinks.value.trim()) {
    await showModal({ title: 'Error', message: 'Paste secondary links first (one per line).' })
    return
  }

  const links = secondaryLinks.value
    .split('\n')
    .map(link => link.trim())
    .filter(link => link.length > 0)

  if (links.length === 0) return

  let mergedLinks = 0

  for (const link of links) {
    try {
      const metadata = await fetchLinkMetadata(link)
      if (!metadata) {
        console.warn(`Invalid link skipped: ${link}`)
        continue
      }

      for (const key of MERGE_KEYS) {
        const current = key === 'parodies'
          ? stripDefaultParody(entry.parodies, metadata.parodies)
          : entry[key]

        entry[key] = mergeList(current, metadata[key])
      }
      mergedLinks += 1
    } catch (err) {
      console.error(`Error processing secondary link: ${link}`, err)
    }
  }

  if (mergedLinks === 0) {
    await showModal({ title: 'Error', message: 'No link could be read. Check the URLs and your connection.' })
    return
  }

  await reportUnknownTags(applyTagFilter())

  await showModal({
    title: 'Success',
    message: `Metadata merged from ${mergedLinks} link(s).`
  })
}

/** Filters the tags typed by hand. */
async function handleFilter() {
  await reportUnknownTags(applyTagFilter())
}

watch(() => props.doujinshi, async (doujinshi) => {
  if (!doujinshi) return

  resetEntry()
  originalFilePath.value = `${doujinshi.path}/${COMIC_INFO_FILE_NAME}`
  doujinshiName.value = doujinshi.name
  entry.pages = String(doujinshi.totalPages)

  if (!doujinshi.hasExistingXml || !doujinshi.existingXmlPath) return

  try {
    const parsed = parseComicInfoXml(await readTextFile(doujinshi.existingXmlPath))

    if (!parsed) {
      console.warn(`Could not parse the existing ${COMIC_INFO_FILE_NAME} of ${doujinshi.name}`)
      return
    }

    // Only the fields the file actually carried overwrite the defaults.
    const take = <K extends keyof TachiyomiEntry>(key: K) => {
      const value = parsed[key]
      if (value) entry[key] = value as TachiyomiEntry[K]
    }

    take('title')
    take('artists')
    take('groups')
    take('url')
    take('status')
    take('parodies')
    take('characters')
    take('tags')
    take('languages')
    take('pages')
  } catch (err) {
    console.error('Error reading the existing ComicInfo.xml:', err)
  }
}, { immediate: true })

onMounted(() => {
  lastFile.value = localStorage.getItem(LAST_FILE_KEY) ?? 'N/A'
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
      <div v-if="doujinshi" class="flex items-center gap-3 md:col-span-2 pb-4">
        <button type="button" class="btn btn-ghost btn-sm shrink-0" @click="emit('back')">
          <span aria-hidden="true">&larr;</span>
          <span>Back to list</span>
        </button>

        <h2 class="section-title min-w-0 flex-1 truncate text-center">{{ doujinshiName }}</h2>

        <!-- An invisible twin of the back button: it holds the mirror space that
             keeps the title centred under the whole header. -->
        <span class="btn btn-ghost btn-sm invisible shrink-0" aria-hidden="true">
          <span aria-hidden="true">&larr;</span>
          <span>Back to list</span>
        </span>
      </div>

      <!-- Left column: what the entry is about, then how it was published -->
      <div class="flex flex-col gap-6">
        <div class="form-section">

          <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <FormRow
              v-for="field in leadingFields"
              :key="field.id"
              :label="field.label"
              :for-id="field.id"
              :class="'sm:col-span-2'"
            >
              <input :id="field.id" type="text" v-bind="bindText(field.key, field.trim === true)" />
            </FormRow>
          </div>
        </div>

        <!-- Publication data: the short fields share one row -->
        <div class="form-section">

          <div class="grid grid-cols-2 gap-3 sm:grid-cols-3">
            <FormRow
              v-for="field in trailingFields"
              :key="field.id"
              :label="field.label"
              :for-id="field.id"
            >
              <input :id="field.id" type="text" v-bind="bindText(field.key, false)" />
            </FormRow>

            <!-- Page count comes from the scan, so it is read only inside an entry -->
            <FormRow label="Pages" for-id="pages-input">
              <input id="pages-input" type="text" v-model="entry.pages" :readonly="doujinshi !== null" />
            </FormRow>

            <FormRow label="Status" for-id="status">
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

          <FormRow label="URL" for-id="url-input">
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
                @click="handleLink"
              >
                Extract Data
              </button>
            </div>
          </FormRow>

          <!-- Extra galleries whose metadata is merged into the matching fields -->
          <FormRow label="Secondary Links" for-id="secondary-links">
            <textarea
              id="secondary-links"
              v-model="secondaryLinks"
              class="resize-y custom-text-area"
              placeholder="Paste one link per line to merge tags, artists, groups, parodies and characters..."
            ></textarea>

            <template #action>
              <button type="button" class="btn btn-sm btn-secondary" @click="handleSecondaryLinks">
                Merge Data
              </button>
            </template>
          </FormRow>
        </div>

        <!-- Tags -->
        <div class="form-section">

          <FormRow label="Tags" for-id="tags-input">
            <textarea
              id="tags-input"
              v-model="entry.tags"
              class="resize-y custom-text-area"
              placeholder="Type tags separated by commas..."
            ></textarea>

            <template #action>
              <button type="button" class="btn btn-sm btn-secondary" @click="handleFilter">
                Filter Tags
              </button>
            </template>
          </FormRow>

          <!-- Tags the filter did not recognize -->
          <p v-if="unknownTags.length > 0" class="break-words text-sm text-amber-300">
            Not recognized (removed): {{ unknownTags.join(', ') }}
          </p>
        </div>
      </div>

      <div class="flex items-center justify-between gap-4 border-t border-zinc-800/60 pt-6 md:col-span-2">
        <p class="truncate text-sm text-zinc-500">
          Last file saved: <span class="font-mono text-zinc-400">{{ lastFile }}</span>
        </p>
        <div class="flex shrink-0 items-center gap-2">
          <button type="button" class="btn" @click="handleClean">Clear</button>
          <button type="submit" class="btn btn-primary">Generate</button>
        </div>
      </div>
    </form>
  </section>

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



