import { isTauri } from '@tauri-apps/api/core'
import { fetch } from '@tauri-apps/plugin-http'
import type { NiyaniyaGallery } from '../utils/niyaniya'

interface RequestPayload {
  method: string;
  gidlist: [number, string][];
  namespace: number;
}

export interface EhentaiMetadata {
  title: string;
  title_jpn: string;
  artist: string;
  group: string;
  parody: string;
  character: string;
  category: string;
  tags: string[];
  filecount: string;
  gid: number;
  token: string;
  error?: string;
}

const API_URL = 'https://api.e-hentai.org/api.php'
const METHOD = 'gdata'
const NAMESPACE = 1
const REQUEST_TIMEOUT_MS = 15_000

/**
 * The endpoint the niyaniya.moe front-end itself calls. It is not documented and
 * it answers 400 unless the request carries the site as its `Origin`, which is a
 * header the webview cannot set on its own; going through the Tauri plugin (Rust)
 * is what makes the request look exactly like the one the site issues.
 */
const NIYANIYA_API_URL = 'https://api.schale.network/books/detail'
const NIYANIYA_ORIGIN = 'https://niyaniya.moe'

/**
 * Reads the gallery metadata through the Tauri HTTP plugin, so the request is
 * issued by Rust. That avoids the CORS restrictions of the webview and lets us
 * apply a timeout.
 */
export const requestMetadata = async (
  gid: number,
  token: string
): Promise<EhentaiMetadata> => {
  if (!isTauri()) {
    throw new Error('The E-Hentai metadata extraction is only available in the desktop app.')
  }

  const payload: RequestPayload = {
    method: METHOD,
    gidlist: [[gid, token]],
    namespace: NAMESPACE
  }

  const controller = new AbortController()
  const timeout = setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS)

  try {
    const response = await fetch(API_URL, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json'
      },
      body: JSON.stringify(payload),
      signal: controller.signal
    })

    if (!response.ok) {
      throw new Error(`The E-Hentai API answered with status ${response.status}.`)
    }

    const body = await response.json()
    const metadata = body?.gmetadata?.[0] as EhentaiMetadata | undefined

    if (!metadata || metadata.error) {
      throw new Error(metadata?.error || 'The E-Hentai API returned an empty response.')
    }

    return metadata
  } catch (error) {
    console.error('Error on the E-Hentai request:', error)
    throw error
  } finally {
    clearTimeout(timeout)
  }
}

/**
 * Reads the gallery metadata of a niyaniya.moe gallery. One request per user
 * action, no retries: the endpoint is rate limited (five per window) and the
 * response is cached by the CDN in front of it.
 */
export const requestNiyaniyaMetadata = async (
  id: number,
  key: string
): Promise<NiyaniyaGallery> => {
  if (!isTauri()) {
    throw new Error('The niyaniya.moe metadata extraction is only available in the desktop app.')
  }

  const controller = new AbortController()
  const timeout = setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS)

  try {
    const response = await fetch(`${NIYANIYA_API_URL}/${id}/${key}`, {
      method: 'GET',
      headers: {
        Accept: 'application/json',
        Origin: NIYANIYA_ORIGIN
      },
      signal: controller.signal
    })

    if (!response.ok) {
      throw new Error(`The niyaniya.moe API answered with status ${response.status}.`)
    }

    const body = await response.json()

    if (!body || typeof body.title !== 'string') {
      throw new Error('The niyaniya.moe API returned an empty response.')
    }

    return body as NiyaniyaGallery
  } catch (error) {
    console.error('Error on the niyaniya.moe request:', error)
    throw error
  } finally {
    clearTimeout(timeout)
  }
}