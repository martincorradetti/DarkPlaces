// What the lists of texts in prvm_cmds.c need from the rest of the engine, see build.rs. The headers
// have it all, and engine.c.

#ifdef _WIN32
// Each C library puts equal texts in another order. Rust does it as on Linux, which this does, too.
static void merge_sort(void *data, size_t count, size_t size, int (*compare)(const void *, const void *))
{
	void **values = (void **)data, **sorted;
	size_t half = count / 2, i = 0, k = half, n;

	if (count < 2)
		return;
	merge_sort(values, half, size, compare);
	merge_sort(values + half, count - half, size, compare);
	sorted = (void **)malloc(count * size);
	for (n = 0;n < count;n++)
		sorted[n] = k == count || (i < half && compare(values + i, values + k) <= 0) ? values[i++] : values[k++];
	memcpy(values, sorted, count * size);
	free(sorted);
}
#define qsort merge_sort
#endif
