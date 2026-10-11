/**
 * Maps the items with a bounded number of concurrent workers, preserving the
 * original order of the input. Keeps the file system calls in the scan phase
 * from being issued one by one (which is slow for large libraries) while still
 * avoiding thousands of simultaneous requests to the backend.
 */
export async function mapWithConcurrency<T, R>(
  items: readonly T[],
  limit: number,
  mapper: (item: T, index: number) => Promise<R>
): Promise<R[]> {
  const results: R[] = new Array(items.length)
  if (items.length === 0) return results

  let nextIndex = 0
  const workerCount = Math.max(1, Math.min(limit, items.length))

  const workers = Array.from({ length: workerCount }, async () => {
    while (nextIndex < items.length) {
      const currentIndex = nextIndex
      nextIndex += 1
      results[currentIndex] = await mapper(items[currentIndex], currentIndex)
    }
  })

  await Promise.all(workers)
  return results
}