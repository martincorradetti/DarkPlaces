/*
Support for comparing two builds of the engine, see rust/difftest/README.md.

This program is free software; you can redistribute it and/or
modify it under the terms of the GNU General Public License
as published by the Free Software Foundation; either version 2
of the License, or (at your option) any later version.

This program is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.

See the GNU General Public License for more details.
*/

#include "quakedef.h"
#include "difftest.h"
#include "cl_particles.h"
#include "lhnet.h"

#include <time.h>
#if defined(__linux__)
# include <unistd.h>
#elif defined(WIN32)
# define PSAPI_VERSION 2 // in kernel32, so that nothing else has to be linked
# include <windows.h>
# include <psapi.h>
#endif
#if defined(__GLIBC__) && (__GLIBC__ > 2 || __GLIBC_MINOR__ >= 33)
# include <malloc.h>
# define HAVE_MALLINFO2 1
#endif

difftest_t difftest;

static double difftest_step;
static FILE *statefile;
static FILE *timefile;
static double framestart;

static const char *Difftest_Parameter(const char *name)
{
	int i = Sys_CheckParm(name);
	if (!i)
		return NULL;
	if (i + 1 >= sys.argc)
		Sys_Error("%s needs a value", name);
	return sys.argv[i + 1];
}

static FILE *Difftest_Open(const char *name)
{
	FILE *file = fopen(name, "wb");
	if (!file)
		Sys_Error("%s: can't write this file", name);
	setvbuf(file, NULL, _IOFBF, 1 << 20);
	return file;
}

void Difftest_Init(void)
{
	const char *value;

	// COMMANDLINEOPTION: Difftest: -difftest_clock <seconds> makes every frame take exactly this long, whatever the real time, and seeds the random numbers with a constant
	if ((value = Difftest_Parameter("-difftest_clock")))
	{
		difftest_step = atof(value);
		if (!(difftest_step > 0 && difftest_step <= 0.1))
			Sys_Error("-difftest_clock needs a time between 0 and 0.1 seconds");
		difftest.fixedclock = true;
	}
	// COMMANDLINEOPTION: Difftest: -difftest_recordinput makes sv_autodemo_perclient 2 record what the client sent, for -difftest_replay
	difftest.recordinput = Sys_CheckParm("-difftest_recordinput") != 0;
	// COMMANDLINEOPTION: Difftest: -difftest_state <file> writes the state of the game after each frame, and every collision trace
	if ((value = Difftest_Parameter("-difftest_state")))
	{
		statefile = Difftest_Open(value);
		fwrite("DPDIFF1\n", 1, 8, statefile);
		difftest.state = true;
	}
	// COMMANDLINEOPTION: Difftest: -difftest_times <file> writes the real duration of each frame and the memory in use after it
	if ((value = Difftest_Parameter("-difftest_times")))
	{
		timefile = Difftest_Open(value);
		fprintf(timefile, "frame,server_time,client_time,microseconds,pool_bytes,heap_bytes,resident_bytes\n");
	}
}

void Difftest_Shutdown(void)
{
	// a truncated file must not look like a complete one
	if (statefile && (fwrite("END\n\0\0\0\0", 1, 8, statefile) != 8 || fclose(statefile)))
		Sys_Error("-difftest_state: error writing the file");
	if (timefile && fclose(timefile))
		Sys_Error("-difftest_times: error writing the file");
	statefile = timefile = NULL;
	difftest.state = false;
}

/*
===============================================================================

FRAME TIMES AND MEMORY

===============================================================================
*/

/// Sys_DirtyTime can't be used because it may be returning the fixed clock.
static double Difftest_RealTime(void)
{
#ifdef WIN32
	LARGE_INTEGER count, frequency;
	QueryPerformanceCounter(&count);
	QueryPerformanceFrequency(&frequency);
	return (double)count.QuadPart / (double)frequency.QuadPart;
#else
	struct timespec ts;
	clock_gettime(CLOCK_MONOTONIC, &ts);
	return (double)ts.tv_sec + ts.tv_nsec / 1000000000.0;
#endif
}

/// Everything from malloc, so unlike the memory pools it includes what Rust allocates. 0 if unknown.
static double Difftest_HeapBytes(void)
{
#ifdef HAVE_MALLINFO2
	struct mallinfo2 info = mallinfo2();
	return (double)info.uordblks + (double)info.hblkhd;
#elif defined(WIN32)
	// the nearest thing: memory that belongs to this process only
	PROCESS_MEMORY_COUNTERS_EX counters;
	if (!GetProcessMemoryInfo(GetCurrentProcess(), (PROCESS_MEMORY_COUNTERS *)&counters, sizeof(counters)))
		return 0;
	return (double)counters.PrivateUsage;
#else
	return 0;
#endif
}

static double Difftest_ResidentBytes(void)
{
#if defined(__linux__)
	double pages = 0;
	FILE *file = fopen("/proc/self/statm", "r");
	if (file)
	{
		if (fscanf(file, "%*s %lf", &pages) != 1)
			pages = 0;
		fclose(file);
	}
	return pages * sysconf(_SC_PAGESIZE);
#elif defined(WIN32)
	PROCESS_MEMORY_COUNTERS counters;
	if (!GetProcessMemoryInfo(GetCurrentProcess(), &counters, sizeof(counters)))
		return 0;
	return (double)counters.WorkingSetSize;
#else
	return 0;
#endif
}

void Difftest_FrameBegin(void)
{
	difftest.clock += difftest_step;
	if (timefile)
		framestart = Difftest_RealTime();
}

void Difftest_FrameEnd(void)
{
	double duration;

	if (!timefile)
		return;
	duration = Difftest_RealTime() - framestart;
	fprintf(timefile, "%u,%.6f,%.6f,%.1f,%.0f,%.0f,%.0f\n", host.framecount, sv.active ? sv.time : 0.0, cls.state == ca_connected ? cl.time : 0.0,
		duration * 1000000.0, (double)Mem_TotalAllocated(), Difftest_HeapBytes(), Difftest_ResidentBytes());
}

/*
===============================================================================

STATE FILE

A sequence of records, each a kind and a number of 32bit words that follow.
rust/difftest/statefile.py reads it and has to match the code below.

Strings are written once, and then referred to by their number.

A block is a set of words that keeps its identity from frame to frame, such as
the fields of one entity. Only the words that changed are written. The layout
record of its class has the name and type of each word, one per line.

===============================================================================
*/

typedef enum record_e
{
	RECORD_STRING = 1,	// number, bytes in the string, the string
	RECORD_LAYOUT,		// class, bytes in the text, the text: "word type name\n" repeated
	RECORD_FRAME,		// side, time (double)
	RECORD_BLOCK,		// class, number, then pairs of word index and value
	RECORD_TRACE,		// the words that LAYOUT_TRACE describes
	RECORD_RESET		// side; all blocks of this side are zero again, and get new layouts
}
record_t;

// these are also the block classes; the client versions have 16 added
typedef enum layout_e
{
	LAYOUT_EDICT,
	LAYOUT_GLOBALS,
	LAYOUT_ENTITY,
	LAYOUT_LIGHT,
	LAYOUT_SCENE,
	LAYOUT_TRACE,
	LAYOUT_COUNT
}
layout_t;
#define LAYOUT_CLIENT 16

static void Difftest_Record(record_t kind, unsigned int words)
{
	unsigned int header[2];
	header[0] = kind;
	header[1] = words;
	fwrite(header, 4, 2, statefile);
}

/// writes a string or layout record
static void Difftest_TextRecord(record_t kind, unsigned int number, const char *text, size_t length)
{
	static const char padding[4] = {0, 0, 0, 0};
	unsigned int header[2];
	header[0] = number;
	header[1] = (unsigned int)length;
	Difftest_Record(kind, (unsigned int)(2 + (length + 3) / 4));
	fwrite(header, 4, 2, statefile);
	fwrite(text, 1, length, statefile);
	fwrite(padding, 1, (4 - length % 4) % 4, statefile);
}

static int Difftest_String(const char *string)
{
	static char **strings;
	static int count, size;
	int i;

	if (!string || !string[0])
		return 0;
	for (i = 0;i < count;i++)
		if (!strcmp(strings[i], string))
			return i + 1;
	// malloc because the memory pools are something to compare
	if (count == size)
	{
		size = size ? size * 2 : 256;
		if (!(strings = (char **)realloc(strings, size * sizeof(*strings))))
			Sys_Error("-difftest_state: out of memory");
	}
	if (!(strings[count] = (char *)malloc(strlen(string) + 1)))
		Sys_Error("-difftest_state: out of memory");
	memcpy(strings[count], string, strlen(string) + 1);
	Difftest_TextRecord(RECORD_STRING, ++count, string, strlen(string));
	return count;
}

/// A growing list of words, and the layout text that describes them.
typedef struct wordlist_s
{
	unsigned int *words;
	int count, size;
	/// only filled in until the layout has been written
	char *text;
	size_t textlength, textsize;
}
wordlist_t;

static void Difftest_Words(wordlist_t *list, const void *data, int count)
{
	if (list->count + count > list->size)
	{
		list->size = (list->count + count) * 2;
		if (!(list->words = (unsigned int *)realloc(list->words, list->size * sizeof(*list->words))))
			Sys_Error("-difftest_state: out of memory");
	}
	memcpy(list->words + list->count, data, count * sizeof(*list->words));
	list->count += count;
}

static void Difftest_Name(wordlist_t *list, int word, char type, const char *name, const char *suffix)
{
	size_t need = strlen(name) + strlen(suffix) + 32;
	if (list->textlength + need > list->textsize)
	{
		list->textsize = (list->textlength + need) * 2;
		if (!(list->text = (char *)realloc(list->text, list->textsize)))
			Sys_Error("-difftest_state: out of memory");
	}
	list->textlength += dpsnprintf(list->text + list->textlength, need, "%i %c %s%s\n", word, type, name, suffix);
}

static qbool layoutwritten[2 * LAYOUT_CLIENT];

/// Adds an array of floats (f), ints (i), strings (s, the numbers) or doubles (d, two words each).
static void Difftest_Put(wordlist_t *list, int layout, char type, const char *name, const void *data, int count)
{
	int i, width = type == 'd' ? 2 : 1;
	char suffix[16];

	if (!layoutwritten[layout])
	{
		for (i = 0;i < count;i++)
		{
			if (count > 1)
				dpsnprintf(suffix, sizeof(suffix), "[%i]", i);
			else
				suffix[0] = 0;
			Difftest_Name(list, list->count + i * width, type, name, suffix);
		}
	}
	Difftest_Words(list, data, count * width);
}

static void Difftest_PutInt(wordlist_t *list, int layout, const char *name, int value)
{
	Difftest_Put(list, layout, 'i', name, &value, 1);
}

static void Difftest_EndLayout(wordlist_t *list, int layout)
{
	if (!layoutwritten[layout])
	{
		Difftest_TextRecord(RECORD_LAYOUT, layout, list->text ? list->text : "", list->textlength);
		layoutwritten[layout] = true;
	}
	list->textlength = 0;
}

/// The words of every block of one class, as last written.
typedef struct shadow_s
{
	unsigned int **blocks;
	int numblocks;
	int words;
}
shadow_t;
static shadow_t shadows[2 * LAYOUT_CLIENT];

static void Difftest_FreeShadow(shadow_t *shadow)
{
	int i;
	for (i = 0;i < shadow->numblocks;i++)
		free(shadow->blocks[i]);
	free(shadow->blocks);
	memset(shadow, 0, sizeof(*shadow));
}

static void Difftest_WriteBlock(int layout, int number, const unsigned int *words, int count)
{
	static unsigned int *changes;
	static int changessize;
	shadow_t *shadow = shadows + layout;
	unsigned int *old, header[2];
	int i, changed = 0;

	if (shadow->words != count)
	{
		if (shadow->words)
			Sys_Error("-difftest_state: block class %i changed from %i to %i words", layout, shadow->words, count);
		shadow->words = count;
	}
	if (number >= shadow->numblocks)
	{
		int size = max(number + 1, shadow->numblocks * 2);
		if (!(shadow->blocks = (unsigned int **)realloc(shadow->blocks, size * sizeof(*shadow->blocks))))
			Sys_Error("-difftest_state: out of memory");
		memset(shadow->blocks + shadow->numblocks, 0, (size - shadow->numblocks) * sizeof(*shadow->blocks));
		shadow->numblocks = size;
	}
	if (!shadow->blocks[number] && !(shadow->blocks[number] = (unsigned int *)calloc(count, sizeof(unsigned int))))
		Sys_Error("-difftest_state: out of memory");
	old = shadow->blocks[number];
	if (!memcmp(old, words, count * sizeof(*words)))
		return;
	if (changessize < count * 2)
	{
		changessize = count * 2;
		if (!(changes = (unsigned int *)realloc(changes, changessize * sizeof(*changes))))
			Sys_Error("-difftest_state: out of memory");
	}
	for (i = 0;i < count;i++)
	{
		if (old[i] != words[i])
		{
			changes[changed++] = i;
			changes[changed++] = words[i];
		}
	}
	memcpy(old, words, count * sizeof(*words));
	Difftest_Record(RECORD_BLOCK, 2 + changed);
	header[0] = layout;
	header[1] = number;
	fwrite(header, 4, 2, statefile);
	fwrite(changes, 4, changed, statefile);
}

static void Difftest_Reset(difftest_side_t side)
{
	unsigned int word = side;
	int i, first = side == DIFFTEST_CLIENT ? LAYOUT_CLIENT : 0;

	for (i = first;i < first + LAYOUT_COUNT;i++)
	{
		Difftest_FreeShadow(shadows + i);
		// traces have no state, so their layout stays
		if (i != first + LAYOUT_TRACE)
			layoutwritten[i] = false;
	}
	Difftest_Record(RECORD_RESET, 1);
	fwrite(&word, 4, 1, statefile);
}

static void Difftest_WriteFrame(difftest_side_t side, double frametime)
{
	unsigned int words[3];
	words[0] = side;
	memcpy(words + 1, &frametime, sizeof(frametime));
	Difftest_Record(RECORD_FRAME, 3);
	fwrite(words, 4, 3, statefile);
}

/// The names of the globals or entity fields of a QuakeC program.
static void Difftest_ProgLayout(prvm_prog_t *prog, wordlist_t *list, const mdef_t *defs, int numdefs, int numwords)
{
	int i, j;
	for (i = 0;i < numdefs;i++)
	{
		const char *name = PRVM_GetString(prog, defs[i].s_name);
		int type = defs[i].type & ~DEF_SAVEGLOBAL;
		int size = type == ev_vector ? 3 : 1;
		if (!name[0] || (int)defs[i].ofs + size > numwords)
			continue;
		for (j = 0;j < size;j++)
			Difftest_Name(list, defs[i].ofs + j, type == ev_vector || type == ev_float ? 'f' : 'i', name, size == 3 ? (j == 0 ? "[0]" : j == 1 ? "[1]" : "[2]") : "");
	}
}

/// All of the memory that QuakeC can see, except string contents.
static void Difftest_WriteProg(prvm_prog_t *prog, int client)
{
	static wordlist_t list;
	int i, layout;

	if (sizeof(prvm_vec_t) != 4)
		Sys_Error("-difftest_state needs 32bit QuakeC values");

	layout = client + LAYOUT_GLOBALS;
	list.count = 0;
	if (!layoutwritten[layout])
		Difftest_ProgLayout(prog, &list, prog->globaldefs, prog->numglobaldefs, prog->numglobals);
	Difftest_EndLayout(&list, layout);
	Difftest_WriteBlock(layout, 0, (const unsigned int *)prog->globals.ip, prog->numglobals);

	// entities past num_edicts are free, and were written as such while they still counted
	layout = client + LAYOUT_EDICT;
	for (i = 0;i < prog->num_edicts;i++)
	{
		prvm_edict_t *ed = PRVM_EDICT_NUM(i);
		list.count = 0;
		if (!layoutwritten[layout])
			Difftest_ProgLayout(prog, &list, prog->fielddefs, prog->numfielddefs, prog->entityfields);
		Difftest_Words(&list, ed->fields.ip, prog->entityfields);
		Difftest_PutInt(&list, layout, "(free)", ed->free);
		Difftest_Put(&list, layout, 'd', "(freetime)", &ed->freetime, 1);
		Difftest_EndLayout(&list, layout);
		Difftest_WriteBlock(layout, i, list.words, list.count);
	}
}

void Difftest_ServerState(void)
{
	static wordlist_t list;
	static unsigned int spawnframe;
	static qbool started;
	prvm_prog_t *prog = SVVM_prog;
	const int layout = LAYOUT_SCENE;

	if (!statefile || !prog->loaded)
		return;
	if (!started || spawnframe != sv.spawnframe)
	{
		started = true;
		spawnframe = sv.spawnframe;
		Difftest_Reset(DIFFTEST_SERVER);
	}
	Difftest_WriteFrame(DIFFTEST_SERVER, sv.time);
	list.count = 0;
	Difftest_PutInt(&list, layout, "num_edicts", prog->num_edicts);
	Difftest_PutInt(&list, layout, "world", Difftest_String(sv.worldname));
	Difftest_EndLayout(&list, layout);
	Difftest_WriteBlock(layout, 0, list.words, list.count);
	Difftest_WriteProg(prog, 0);
}

static void Difftest_WriteEntity(int number, const entity_t *ent, qbool active)
{
	static wordlist_t list;
	const entity_render_t *render = &ent->render;
	const int layout = LAYOUT_CLIENT + LAYOUT_ENTITY;
	int i, model = active && render->model ? Difftest_String(render->model->name) : 0;

	list.count = 0;
	Difftest_PutInt(&list, layout, "active", active);
	Difftest_Put(&list, layout, 's', "model", &model, 1);
	Difftest_Put(&list, layout, 'f', "matrix", &render->matrix.m[0][0], 16);
	Difftest_Put(&list, layout, 'f', "alpha", &render->alpha, 1);
	Difftest_Put(&list, layout, 'f', "scale", &render->scale, 1);
	Difftest_Put(&list, layout, 'i', "skinnum", &render->skinnum, 1);
	Difftest_Put(&list, layout, 'i', "effects", &render->effects, 1);
	Difftest_Put(&list, layout, 'i', "flags", &render->flags, 1);
	for (i = 0;i < MAX_FRAMEGROUPBLENDS;i++)
	{
		Difftest_Put(&list, layout, 'i', i ? "blend_frame" : "frame", &render->framegroupblend[i].frame, 1);
		Difftest_Put(&list, layout, 'f', i ? "blend_lerp" : "lerp", &render->framegroupblend[i].lerp, 1);
	}
	// entities that aren't in use keep old data that nothing reads
	if (!active)
		memset(list.words, 0, list.count * sizeof(*list.words));
	Difftest_EndLayout(&list, layout);
	Difftest_WriteBlock(layout, number, list.words, list.count);
}

static void Difftest_WriteLight(int number, const dlight_t *light)
{
	static wordlist_t list;
	const int layout = LAYOUT_CLIENT + LAYOUT_LIGHT;

	list.count = 0;
	Difftest_Put(&list, layout, 'f', "radius", &light->radius, 1);
	Difftest_Put(&list, layout, 'f', "origin", light->origin, 3);
	Difftest_Put(&list, layout, 'f', "color", light->color, 3);
	if (light->radius <= 0)
		memset(list.words, 0, list.count * sizeof(*list.words));
	Difftest_EndLayout(&list, layout);
	Difftest_WriteBlock(layout, number, list.words, list.count);
}

void Difftest_ClientState(void)
{
	static wordlist_t list;
	static int numentities, numlights;
	static model_t *worldmodel;
	const int layout = LAYOUT_CLIENT + LAYOUT_SCENE;
	prvm_prog_t *prog = CLVM_prog;
	double position[3], velocity[3], size = 0, alpha = 0;
	int i, j, particles = 0;
	int stats[r_stat_count];

	if (!statefile || cls.signon != SIGNONS || !cl.worldmodel)
		return;
	if (worldmodel != cl.worldmodel)
	{
		worldmodel = cl.worldmodel;
		numentities = numlights = 0;
		Difftest_Reset(DIFFTEST_CLIENT);
	}
	Difftest_WriteFrame(DIFFTEST_CLIENT, cl.time);

	// there can be thousands of particles, so only their sums are compared
	VectorClear(position);
	VectorClear(velocity);
	for (i = 0;i < cl.num_particles;i++)
	{
		const particle_t *p = cl.particles + i;
		if (!p->typeindex)
			continue;
		particles++;
		for (j = 0;j < 3;j++)
		{
			position[j] += p->org[j];
			velocity[j] += p->vel[j];
		}
		size += p->size;
		alpha += p->alpha;
	}

	list.count = 0;
	Difftest_Put(&list, layout, 'f', "view_matrix", &r_refdef.view.matrix.m[0][0], 16);
	Difftest_Put(&list, layout, 'f', "viewangles", cl.viewangles, 3);
	Difftest_Put(&list, layout, 'i', "stats", cl.stats, MAX_CL_STATS);
	Difftest_PutInt(&list, layout, "particles", particles);
	Difftest_Put(&list, layout, 'd', "particle_origin_sum", position, 3);
	Difftest_Put(&list, layout, 'd', "particle_velocity_sum", velocity, 3);
	Difftest_Put(&list, layout, 'd', "particle_size_sum", &size, 1);
	Difftest_Put(&list, layout, 'd', "particle_alpha_sum", &alpha, 1);
	Difftest_PutInt(&list, layout, "scene_entities", r_refdef.scene.numentities);
	// what was drawn, such as triangles and shadows; the numbers are those of r_stat_t in r_stats.h
	memcpy(stats, r_refdef.stats, sizeof(stats));
	// how full the vertex buffers are depends on when the graphics driver is done with old ones
	memset(stats + r_stat_bufferdatacurrent_vertex, 0, (r_stat_animcache_skeletal_count - r_stat_bufferdatacurrent_vertex) * sizeof(stats[0]));
	Difftest_Put(&list, layout, 'i', "render_stats", stats, r_stat_count);
	Difftest_EndLayout(&list, layout);
	Difftest_WriteBlock(layout, 0, list.words, list.count);

	numentities = max(numentities, cl.num_entities);
	for (i = 0;i < min(numentities, cl.max_entities);i++)
		Difftest_WriteEntity(i, cl.entities + i, i < cl.num_entities && cl.entities_active[i]);
	numlights = max(numlights, cl.num_dlights);
	for (i = 0;i < min(numlights, cl.max_dlights);i++)
		Difftest_WriteLight(i, cl.dlights + i);
	if (prog->loaded)
		Difftest_WriteProg(prog, LAYOUT_CLIENT);
}

void Difftest_WriteTrace(difftest_side_t side, const trace_t *trace, const vec3_t start, const vec3_t mins, const vec3_t maxs, const vec3_t end, int type, prvm_edict_t *passedict, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask, float extend)
{
	static wordlist_t list;
	const int layout = LAYOUT_TRACE;
	prvm_prog_t *prog = side == DIFFTEST_CLIENT ? CLVM_prog : SVVM_prog;
	int texture;

	texture = trace->hittexture ? Difftest_String(trace->hittexture->name) : 0;
	list.count = 0;
	// what was asked: rust/difftest/statefile.py relies on "extend" being the last of these
	Difftest_PutInt(&list, layout, "side", side);
	Difftest_PutInt(&list, layout, "movetype", type);
	Difftest_PutInt(&list, layout, "passedict", passedict && prog->loaded ? PRVM_NUM_FOR_EDICT(passedict) : -1);
	Difftest_Put(&list, layout, 'f', "start", start, 3);
	Difftest_Put(&list, layout, 'f', "mins", mins, 3);
	Difftest_Put(&list, layout, 'f', "maxs", maxs, 3);
	Difftest_Put(&list, layout, 'f', "end", end, 3);
	Difftest_PutInt(&list, layout, "hitsupercontentsmask", hitsupercontentsmask);
	Difftest_PutInt(&list, layout, "skipsupercontentsmask", skipsupercontentsmask);
	Difftest_PutInt(&list, layout, "skipmaterialflagsmask", skipmaterialflagsmask);
	Difftest_Put(&list, layout, 'f', "extend", &extend, 1);
	// what was found
	Difftest_PutInt(&list, layout, "allsolid", trace->allsolid);
	Difftest_PutInt(&list, layout, "startsolid", trace->startsolid);
	Difftest_PutInt(&list, layout, "worldstartsolid", trace->worldstartsolid);
	Difftest_PutInt(&list, layout, "bmodelstartsolid", trace->bmodelstartsolid);
	Difftest_PutInt(&list, layout, "inopen", trace->inopen);
	Difftest_PutInt(&list, layout, "inwater", trace->inwater);
	Difftest_Put(&list, layout, 'd', "fraction", &trace->fraction, 1);
	Difftest_Put(&list, layout, 'd', "endpos", trace->endpos, 3);
	Difftest_Put(&list, layout, 'f', "plane_normal", trace->plane.normal, 3);
	Difftest_Put(&list, layout, 'f', "plane_dist", &trace->plane.dist, 1);
	Difftest_PutInt(&list, layout, "ent", trace->ent && prog->loaded ? PRVM_NUM_FOR_EDICT((prvm_edict_t *)trace->ent) : -1);
	Difftest_PutInt(&list, layout, "startsupercontents", trace->startsupercontents);
	Difftest_PutInt(&list, layout, "hitsupercontents", trace->hitsupercontents);
	Difftest_PutInt(&list, layout, "hitq3surfaceflags", trace->hitq3surfaceflags);
	Difftest_Put(&list, layout, 's', "hittexture", &texture, 1);
	Difftest_Put(&list, layout, 'd', "startdepth", &trace->startdepth, 1);
	Difftest_Put(&list, layout, 'd', "startdepthnormal", trace->startdepthnormal, 3);
	Difftest_EndLayout(&list, layout);
	Difftest_Record(RECORD_TRACE, list.count);
	fwrite(list.words, 4, list.count, statefile);
}

/*
===============================================================================

INPUT REPLAY

Demos recorded with sv_autodemo_perclient 2 hold the messages that the player
sent, next to the ones that the server sent. Here the server gets the former
again. The latter only tell when: each starts with the server time.

===============================================================================
*/

static unsigned char *replaydata;
static fs_offset_t replaysize, replayposition;
static lhnetsocket_t *replaysockets[2]; // the server's end and the player's
static qbool replaydone;

static void Difftest_StartReplay(const char *name)
{
	int i;
	lhnetaddress_t addresses[2];

	replaydata = FS_LoadFile(name, sv_mempool, false, &replaysize);
	if (!replaydata)
		Sys_Error("-difftest_replay: can't read %s", name);
	// skip the CD track
	while (replayposition < replaysize && replaydata[replayposition++] != '\n');

	for (i = 0;i < 2;i++)
	{
		LHNETADDRESS_FromString(&addresses[i], "local", 26000 + i);
		replaysockets[i] = LHNET_OpenSocket_Connectionless(&addresses[i]);
		if (!replaysockets[i])
			Sys_Error("-difftest_replay: can't open a loopback socket");
	}
	SV_ConnectClient(0, NetConn_Open(replaysockets[0], &addresses[1]));
}

static void Difftest_EndReplay(void)
{
	Con_Printf("Replay done at server time %f\n", sv.time);
	replaydone = true;
	host.state = host_shutdown;
}

void Difftest_ReplayInput(void)
{
	netconn_t *conn;
	lhnetaddress_t address;
	static unsigned char packet[NET_HEADERSIZE + NET_MAXMESSAGE];
	static const char *name;
	static qbool checked;

	if (!checked)
	{
		checked = true;
		// COMMANDLINEOPTION: Difftest: -difftest_replay <demo> makes a dedicated server receive the player input in a demo that was recorded with -difftest_recordinput and sv_autodemo_perclient 2, and quit after it
		name = Difftest_Parameter("-difftest_replay");
	}
	if (!name || replaydone || !sv.active)
		return;
	if (cls.state != ca_dedicated)
		Sys_Error("-difftest_replay needs a dedicated server");
	if (!replaydata)
		Difftest_StartReplay(name);

	host_client = svs.clients;
	if (!host_client->active || !(conn = host_client->netconnection))
	{
		Difftest_EndReplay();
		return;
	}
	// receive everything at once and without loss
	while (LHNET_Read(replaysockets[1], packet, sizeof(packet), &address) > 0);
	conn->sendMessageLength = 0;
	conn->nq.ackSequence = conn->nq.sendSequence;
	conn->lastMessageTime = host.realtime;
	conn->timeout = host.realtime + 60;

	while (replayposition + 16 <= replaysize)
	{
		unsigned int size = BuffLittleLong(replaydata + replayposition);
		qbool fromclient = (size & DEMOMSG_CLIENT_TO_SERVER) != 0;
		const unsigned char *message = replaydata + replayposition + 16;

		size &= ~DEMOMSG_CLIENT_TO_SERVER;
		if (size > (unsigned int)(replaysize - replayposition - 16) || size > (unsigned int)sv_message.maxsize)
			Sys_Error("-difftest_replay: bad message size %u in %s", size, name);
		if (fromclient)
		{
			// the player can't have answered what isn't sent yet
			if (host_client->sendsignon == 1)
				return;
			SZ_Clear(&sv_message);
			SZ_Write(&sv_message, message, size);
			MSG_BeginReading(&sv_message);
			SV_ReadClientMessage();
			replayposition += 16 + size;
			if (!host_client->active || !host_client->netconnection)
			{
				Difftest_EndReplay();
				return;
			}
		}
		else
		{
			// wait until the server has sent this too
			if (size >= 5 && message[0] == svc_time && BuffLittleFloat(message + 1) > (float)sv.time)
				return;
			replayposition += 16 + size;
			// before the player is in the game there are no times to go by
			if (!host_client->begun)
				return;
		}
	}
	Difftest_EndReplay();
}
