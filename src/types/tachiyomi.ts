/**
 * Metadata of one library entry.
 *
 * The field names are the ones the local source of Mihon/Aniyomi reads out of
 * `ComicInfo.xml`, so they are part of the file format and not a free choice.
 */
export interface TachiyomiEntry {
  title: string;
  summary?: string;
  artists: string;
  groups: string;
  parodies: string;
  characters: string;
  url: string;
  tags: string;
  languages: string;
  pages: string;
  status: TachiyomiStatus;
}

/** Values the reader accepts in `PublishingStatusTachiyomi`. */
export type TachiyomiStatus =
  | 'Unknown'
  | 'Ongoing'
  | 'Completed'
  | 'Licensed'
  | 'Publishing finished'
  | 'Cancelled'
  | 'On hiatus';
