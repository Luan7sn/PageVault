export interface ChapterInfo {
  name: string
  path: string
  pageCount: number
  sizeBytes?: number
}

export interface SeriesInfo {
  name: string
  path: string
  chapters: ChapterInfo[]
  coverPath: string | null
  totalPages: number
  totalBytes?: number
  hasExistingXml: boolean
  existingXmlPath: string | null
}
