// The parts of the engine that the migrated files call, for tests and
// benchmarks. Both the C files and their Rust replacements use these.

#include "quakedef.h"
#include "protocol.h"
#include <setjmp.h>
#include "utf8lib.h"
#include <ctype.h>
#include "parts.h" // from the engine's own files, see build.rs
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

void Con_Print(const char *text)
{
	Con_Printf("%s", text);
}

size_t dp__strlcpy(char *dst, const char *src, size_t dsize, const char *func, unsigned line)
{
	size_t length = strlen(src);

	if (length >= dsize)
		abort(); // no replacement has to deal with this
	memcpy(dst, src, length + 1);
	return length;
}

size_t dp__strlcat(char *dst, const char *src, size_t dsize, const char *func, unsigned line)
{
	size_t length = strlen(dst);

	return length + dp__strlcpy(dst + length, src, dsize - length, func, line);
}

int dpsnprintf(char *buffer, size_t buffersize, const char *format, ...)
{
	va_list args;
	int length;

	va_start(args, format);
	length = vsnprintf(buffer, buffersize, format, args);
	va_end(args);
	return length < 0 || (size_t)length >= buffersize ? -1 : length; // the engine also prints a warning
}

// The engine clears all memory. Fill what comes from the temporary pool, because
// nothing should depend on that by accident.
mempool_t *tempmempool;
static char pools[2];
mempool_t *zonemempool = (mempool_t *)&pools[0];
static _Thread_local int allocations;

void *oracle_pool(void)
{
	return &pools[1];
}

int oracle_allocations(void)
{
	return allocations;
}

void *_Mem_Alloc(mempool_t *pool, void *data, size_t size, size_t alignment, const char *filename, int fileline)
{
	void *memory = malloc(size);

	if (!memory || data)
		abort();
	allocations++;
	return memset(memory, pool == tempmempool ? 0xa5 : 0, size);
}

void _Mem_Free(void *data, const char *filename, int fileline)
{
	allocations--;
	free(data);
}

// The layout of the structures that both languages use.
size_t oracle_entity_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(entity_state_t), offsetof(entity_state_t, netcenter), offsetof(entity_state_t, effects),
		offsetof(entity_state_t, number), offsetof(entity_state_t, traileffectnum), offsetof(entity_state_t, light),
		offsetof(entity_state_t, active), offsetof(entity_state_t, flags), offsetof(entity_state_t, tagindex),
		offsetof(entity_state_t, glowmod), offsetof(entity_state_t, framegroupblend),
		offsetof(entity_state_t, skeletonobject), sizeof(entity_frame_t), offsetof(entity_frame_t, eye),
		offsetof(entity_frame_t, entitydata), sizeof(entityframe_database_t),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

cvar_t developer_networkentities;

void oracle_set_verbosity(int value)
{
	developer_networkentities.integer = value;
}

void oracle_begin_commit(entityframe4_database_t *d, int commit, int framenum)
{
	d->currentcommit = d->commit + commit;
	d->currentcommit->framenum = framenum;
	d->currentcommit->numentities = 0;
}

unsigned long long oracle_commits(const entityframe4_database_t *d)
{
	unsigned long long used = 0;
	int i;

	for (i = 0;i < MAX_ENTITY_HISTORY;i++)
		used |= (unsigned long long)(d->commit[i].numentities != 0) << i;
	return used;
}

size_t oracle_database4_size(void)
{
	return sizeof(entityframe4_database_t);
}

static _Thread_local jmp_buf abortframe;

void Host_Error(const char *error, ...)
{
	longjmp(abortframe, 1);
}

qbool oracle_catch(void (*call)(sizebuf_t *, unsigned int, unsigned long long), sizebuf_t *sb, unsigned int operation, unsigned long long value)
{
	if (setjmp(abortframe))
		return true;
	call(sb, operation, value);
	return false;
}

void oracle_message(sizebuf_t *sb, unsigned char *data, int size, qbool overflow)
{
	memset(sb, 0, sizeof(*sb));
	sb->data = data;
	sb->maxsize = size;
	sb->allowoverflow = overflow;
}

void oracle_message_state(const sizebuf_t *sb, int *out)
{
	out[0] = sb->overflowed;
	out[1] = sb->maxsize;
	out[2] = sb->cursize;
	out[3] = sb->readcount;
	out[4] = sb->badread;
}

int oracle_list_length(const stringlist_t *list)
{
	return list->numstrings;
}

const char *oracle_list_string(const stringlist_t *list, int index)
{
	return list->strings[index];
}

void Cvar_RegisterVariable(cvar_t *variable)
{
	variable->integer = atoi(variable->string);
	variable->defstring = variable->string;
}

void oracle_change_setting(cvar_t *variable, int value)
{
	variable->integer = value;
}

// Whether two settings are the same in each field that is set before the engine
// registers them.
qbool oracle_same_setting(const cvar_t *a, const cvar_t *b)
{
	return a->flags == b->flags && !strcmp(a->name, b->name) && !strcmp(a->string, b->string)
		&& !strcmp(a->description, b->description) && a->integer == b->integer
		&& !strcmp(a->defstring, b->defstring) && !a->callback && !a->aliases && !a->aliases_size
		&& !a->initstring && !a->next;
}

size_t oracle_setting_size(void)
{
	return sizeof(cvar_t);
}
