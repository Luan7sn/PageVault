export interface ChapterInfo {
  name: string
  path: string
  images: string[]
}

export interface DoujinshiInfo {
  name: string
  path: string
  chapters: ChapterInfo[]
  coverPath: string | null
  totalPages: number
  hasExistingXml: boolean
  existingXmlPath: string | null
}