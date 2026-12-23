// The parts of the engine that the migrated files call, for tests and
// benchmarks. Both the C files and their Rust replacements use these.

#include "darkplaces.h"
#undef vsnprintf // the engine only allows its own version

// Tests run in parallel threads.
static _Thread_local char console[1 << 18];
static _Thread_local size_t console_length;

const char *oracle_console(size_t *length)
{
	*length = console_length;
	console_length = 0;
	return console;
}

void Con_Printf(const char *format, ...)
{
	va_list args;
	size_t space = sizeof(console) - console_length;
	int length;

	va_start(args, format);
	length = vsnprintf(console + console_length, space, format, args);
	va_end(args);
	if (length < 0 || (size_t)length >= space)
		abort(); // the test has to read it more often
	console_length += length;
}

size_t dp__strlcpy(char *dst, const char *src, size_t dsize, const char *func, unsigned line)
{
	size_t length = strlen(src);

	if (length >= dsize)
		abort(); // no replacement has to deal with this
	memcpy(dst, src, length + 1);
	return length;
}

int dpsnprintf(char *buffer, size_t buffersize, const char *format, ...)
{
	va_list args;
	int length;

	va_start(args, format);
	length = vsnprintf(buffer, buffersize, format, args);
	va_end(args);
	if (length < 0 || (size_t)length >= buffersize)
		abort();
	return length;
}

// Fills the memory, because the engine clears it and nothing should depend on
// that by accident.
mempool_t *tempmempool;

void *_Mem_Alloc(mempool_t *pool, void *data, size_t size, size_t alignment, const char *filename, int fileline)
{
	void *memory = malloc(size);

	if (!memory || data)
		abort();
	return memset(memory, 0xa5, size);
}

void _Mem_Free(void *data, const char *filename, int fileline)
{
	free(data);
}
