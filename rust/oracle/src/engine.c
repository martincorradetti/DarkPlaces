// The parts of the engine that the migrated files call, for tests and
// benchmarks. Both the C files and their Rust replacements use these.

#include "quakedef.h"
#include <malloc.h>
#ifdef _WIN32
#define malloc_usable_size _msize
#endif
#include "protocol.h"
#include <setjmp.h>
#include "utf8lib.h"
#include "model_shared.h"
#include "image.h"
#include "meshqueue.h"
#include "snd_main.h"
#include "cl_video.h"
#include "difftest.h"
#include <ctype.h>
#ifndef WIN32
#include <dlfcn.h>
#include <sched.h>
#endif
sys_t sys;
void *Mod_Skeletal_AnimateVertices_AllocBuffers(size_t nbytes);
char com_token[MAX_INPUTLINE];
unsigned com_token_len;
#define XMP_NAME_SIZE 64
#define XMP_MAX_MOD_LENGTH 256
typedef char *xmp_context;
#include "parts.h" // from the engine's own files, see build.rs
#undef vsnprintf // the engine only allows its own version

// Tests run in parallel threads. This is too large for memory of the thread itself, which
// is a part of its stack.
#define CONSOLE_SIZE (1 << 22)
static _Thread_local char *console;
static _Thread_local size_t console_length;

static char *console_start(void)
{
	if (!console && !(console = malloc(CONSOLE_SIZE)))
		abort();
	return console;
}

const char *oracle_console(size_t *length)
{
	*length = console_length;
	console_length = 0;
	return console_start();
}

// Something that happens with each text for the console, but not again while it runs.
static _Thread_local struct { void (*call)(void *); void *data; } while_printing;
static void call_while_printing(void);

void oracle_while_printing(void (*call)(void *), void *data)
{
	while_printing.call = call;
	while_printing.data = data;
}

void Con_Printf(const char *format, ...)
{
	va_list args;
	size_t space = CONSOLE_SIZE - console_length;
	int length;

	va_start(args, format);
	length = vsnprintf(console_start() + console_length, space, format, args);
	va_end(args);
	if (length < 0 || (size_t)length >= space)
		abort(); // the test has to read it more often
	console_length += length;
	if (while_printing.call)
		call_while_printing();
}

void Con_DPrintf(const char *format, ...)
{
	va_list args;
	char text[1024];

	va_start(args, format);
	vsnprintf(text, sizeof(text), format, args);
	va_end(args);
	Con_Printf("debug: %s", text);
}

void Con_DPrint(const char *text)
{
	Con_DPrintf("%s", text);
}

void Con_Print(const char *text)
{
	Con_Printf("%s", text);
}

size_t dp__strlcat(char *dst, const char *src, size_t dsize, const char *func, unsigned line)
{
	size_t length = strlen(dst);

	return length + dp__strlcpy(dst + length, src, dsize - length, func, line);
}

static _Thread_local qbool show_truncated; // only some tests look at it

int dpsnprintf(char *buffer, size_t buffersize, const char *format, ...)
{
	va_list args;
	int length;

	va_start(args, format);
	length = vsnprintf(buffer, buffersize, format, args);
	va_end(args);
	if (length >= 0 && (size_t)length < buffersize)
		return length;
	if (show_truncated)
		Con_Printf("truncated to %s\n", buffer); // the engine prints a warning
	return -1;
}

// The engine clears all memory. Fill what comes from the temporary pool, because
// nothing should depend on that by accident.
mempool_t *tempmempool;
static char pools[2];
mempool_t *zonemempool = (mempool_t *)&pools[0];
static _Thread_local int allocations;
static _Thread_local size_t last_allocation;
static _Thread_local qbool clear_temporary; // for a file that relies on it
static _Thread_local qbool resizes; // for a file that needs what was in a block that grows

void *oracle_pool(void)
{
	return &pools[1];
}

int oracle_allocations(void)
{
	return allocations;
}

// The size of the last new block of memory.
size_t oracle_last_allocation(void)
{
	return last_allocation;
}

mempool_t *_Mem_AllocPool(const char *name, unsigned flags, mempool_t *parent, const char *filename, int fileline)
{
	return (mempool_t *)&pools[1];
}

void _Mem_Free(void *data, const char *filename, int fileline);
int oracle_locks(void);
static void *resize_queue(void *data, size_t size);

// The sizes of the last blocks, for what needs Mem_Size.
static _Thread_local struct { void *memory; size_t size; } blocks[16];
static _Thread_local unsigned int block;

size_t oracle_memory_size(void *data)
{
	unsigned int i;

	for (i = 1;i <= 16;i++)
		if (blocks[(block - i) % 16].memory == data)
			return blocks[(block - i) % 16].size;
	abort();
}

// The pools of programs that a loader has made, which can be freed. The first belongs to C.
static char program_pools[2];
static _Thread_local struct { void *memory; size_t size; const mempool_t *pool; } *owned;
static _Thread_local int owned_count, owned_space;

static void *own(mempool_t *pool, void *memory, size_t size)
{
	if ((char *)pool != program_pools && (char *)pool != program_pools + 1)
		return memory;
	if (owned_count == owned_space && !(owned = realloc(owned, (owned_space = owned_space * 2 + 64) * sizeof(*owned))))
		abort();
	owned[owned_count].memory = memory;
	owned[owned_count].size = size;
	owned[owned_count++].pool = pool;
	return memory;
}

static void disown(void *memory)
{
	int i;

	for (i = owned_count - 1;i >= 0;i--)
		if (owned[i].memory == memory)
		{
			owned[i] = owned[--owned_count];
			return;
		}
}

// How many blocks and bytes such a pool has. The blocks can be freed, too.
size_t oracle_program_memory(int version, size_t *bytes, qbool release)
{
	size_t count = 0;
	int i;

	*bytes = 0;
	for (i = owned_count - 1;i >= 0;i--)
		if ((const char *)owned[i].pool == program_pools + version)
		{
			count++;
			*bytes += owned[i].size;
			if (release)
				_Mem_Free(owned[i].memory, __FILE__, __LINE__);
		}
	return count;
}

void _Mem_FreePool(mempool_t **pool, const char *filename, int fileline)
{
	size_t bytes, count = oracle_program_memory((int)((char *)*pool - program_pools), &bytes, true);

	Con_Printf("free %i blocks, %i bytes\n", (int)count, (int)bytes);
	*pool = NULL;
}

void *_Mem_Alloc(mempool_t *pool, void *data, size_t size, size_t alignment, const char *filename, int fileline)
{
	// Large blocks are only cleared where something uses them.
	qbool large = size > 1 << 20;
	void *memory;

	if (oracle_locks()) // only taskqueue.c does this with a lock
		return resize_queue(data, size);
	memory = large || resizes ? calloc(size, 1) : malloc(size); // calloc clears the whole block
	if (!size)
	{
		free(memory);
		_Mem_Free(data, filename, fileline);
		return NULL;
	}
	if (!memory)
		abort();
	blocks[block % 16].memory = memory;
	blocks[block++ % 16].size = size;
	if (resizes)
	{
		if (data)
		{
			memcpy(memory, data, min(size, malloc_usable_size(data)));
			_Mem_Free(data, filename, fileline);
		}
		else if (pool == tempmempool && !clear_temporary)
			memset(memory, 0xa5, size);
		allocations++;
		return own(pool, memory, size);
	}
	if (data)
	{
		// No caller needs what was there, and nothing should depend on it.
		_Mem_Free(data, filename, fileline);
		allocations++;
		return memset(memory, 0xa5, size);
	}
	allocations++;
	last_allocation = size;
	if (large && pool != tempmempool)
		return memory;
	return memset(memory, pool == tempmempool && !clear_temporary ? 0xa5 : 0, size);
}

void _Mem_Free(void *data, const char *filename, int fileline)
{
	if (!data)
		return;
	allocations--;
	disown(data);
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

// It can catch errors by itself.
static void call_while_printing(void)
{
	void (*call)(void *) = while_printing.call;
	jmp_buf before;

	memcpy(before, abortframe, sizeof(before));
	while_printing.call = NULL;
	call(while_printing.data);
	while_printing.call = call;
	memcpy(abortframe, before, sizeof(before));
}

static _Thread_local char error_text[256];

void Host_Error(const char *error, ...)
{
	va_list args;

	va_start(args, error);
	vsnprintf(error_text, sizeof(error_text), error, args);
	va_end(args);
	longjmp(abortframe, 1);
}

// What the last error of this thread said.
const char *oracle_error(void)
{
	return error_text;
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

static cvar_t *last_setting;
static _Thread_local struct { cvar_t *list[64]; unsigned int count; } settings; // the last ones

// The setting that was registered last, for those that other files don't see.
cvar_t *oracle_last_setting(void)
{
	return last_setting;
}

// The same, with a name.
cvar_t *oracle_find_setting(const char *name)
{
	int i;

	for (i = 0;i < 64;i++)
		if (settings.list[i] && !strcmp(settings.list[i]->name, name))
			return settings.list[i];
	return NULL;
}

void Cvar_RegisterVariable(cvar_t *variable)
{
	last_setting = variable;
	settings.list[settings.count++ % 64] = variable;
	variable->integer = atoi(variable->string);
	variable->value = atof(variable->string);
	variable->defstring = variable->string;
}

void oracle_change_setting(cvar_t *variable, int value)
{
	variable->integer = value;
	variable->value = value;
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

size_t oracle_model_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(mplane_t), offsetof(mplane_t, normal), offsetof(mplane_t, dist), offsetof(mplane_t, type),
		sizeof(mnode_t), offsetof(mnode_t, plane), offsetof(mnode_t, portals), offsetof(mnode_t, mins), offsetof(mnode_t, children),
		sizeof(mleaf_t), offsetof(mleaf_t, plane), offsetof(mleaf_t, portals), offsetof(mleaf_t, mins), offsetof(mleaf_t, clusterindex),
		offsetof(mleaf_t, numleafsurfaces), offsetof(mleaf_t, firstleafsurface), offsetof(mleaf_t, portalmarkid),
		sizeof(mportal_t), offsetof(mportal_t, next), offsetof(mportal_t, past), offsetof(mportal_t, numpoints),
		offsetof(mportal_t, points), offsetof(mportal_t, plane), sizeof(mvertex_t),
		sizeof(msurface_t), offsetof(msurface_t, num_triangles), offsetof(msurface_t, num_firsttriangle), offsetof(msurface_t, mins), offsetof(msurface_t, maxs),
		sizeof(surfmesh_t), offsetof(surfmesh_t, num_triangles), offsetof(surfmesh_t, data_element3i), offsetof(surfmesh_t, num_vertices), offsetof(surfmesh_t, data_vertex3f),
		offsetof(model_t, num_surfaces), offsetof(model_t, data_surfaces), offsetof(model_t, surfmesh), offsetof(model_t, brush),
		offsetof(model_t, brush.data_nodes), offsetof(model_t, brush.num_leafs), offsetof(model_t, brush.data_leafs),
		offsetof(surfmesh_t, data_svector3f), offsetof(surfmesh_t, data_normal3f), offsetof(surfmesh_t, data_blendweights),
		offsetof(surfmesh_t, num_blends), offsetof(surfmesh_t, blends),
		sizeof(aliasbone_t), offsetof(aliasbone_t, parent), offsetof(model_t, num_bones), offsetof(model_t, data_bones),
		offsetof(model_t, num_posescale), offsetof(model_t, num_poses), offsetof(model_t, data_poses7s), offsetof(model_t, data_baseboneposeinverse),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

size_t oracle_model_size(void)
{
	return sizeof(model_t);
}

void *Mod_Skeletal_AnimateVertices_AllocBuffers(size_t nbytes)
{
	static _Thread_local void *buffer;
	static _Thread_local size_t size;

	if (size < nbytes)
	{
		free(buffer);
		buffer = calloc(1, nbytes); // aligned to 16 bytes, like the engine's
		size = nbytes;
	}
	return buffer;
}

void oracle_debug_bone(int bone, int component, float value, const float *scale)
{
	r_skeletal_debugbone.integer = bone;
	r_skeletal_debugbonecomponent.integer = component;
	r_skeletal_debugbonevalue.value = value;
	r_skeletal_debugtranslatex.value = scale[0];
	r_skeletal_debugtranslatey.value = scale[1];
	r_skeletal_debugtranslatez.value = scale[2];
}

size_t oracle_skeletal_layout(size_t *out)
{
	size_t layout[] =
	{
		MAX_FRAMEBLENDS, sizeof(frameblend_t), offsetof(frameblend_t, subframe), offsetof(frameblend_t, lerp),
		sizeof(skeleton_t), offsetof(skeleton_t, relativetransforms),
		sizeof(blendweights_t), offsetof(blendweights_t, index), offsetof(blendweights_t, influence),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

cvar_t developer_extra;
r_refdef_t r_refdef;

void oracle_set_checks(int value)
{
	developer_extra.integer = value;
}

// How many traces were found in the cache, and how many weren't, since the last call.
void oracle_cache_counts(int *out)
{
	out[0] = r_refdef.stats[r_stat_photoncache_cached];
	out[1] = r_refdef.stats[r_stat_photoncache_traced];
	r_refdef.stats[r_stat_photoncache_cached] = r_refdef.stats[r_stat_photoncache_traced] = 0;
}

size_t oracle_collision_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(trace_t), offsetof(trace_t, allsolid), offsetof(trace_t, startsolid), offsetof(trace_t, worldstartsolid),
		offsetof(trace_t, bmodelstartsolid), offsetof(trace_t, inopen), offsetof(trace_t, inwater), offsetof(trace_t, fraction),
		offsetof(trace_t, endpos), offsetof(trace_t, plane), offsetof(trace_t, ent), offsetof(trace_t, hitsupercontentsmask),
		offsetof(trace_t, skipsupercontentsmask), offsetof(trace_t, skipmaterialflagsmask), offsetof(trace_t, startsupercontents),
		offsetof(trace_t, hitsupercontents), offsetof(trace_t, hitq3surfaceflags), offsetof(trace_t, hittexture),
		offsetof(trace_t, startfound), offsetof(trace_t, startdepth), offsetof(trace_t, startdepthnormal), offsetof(trace_t, starttexture),
		sizeof(colplanef_t), offsetof(colplanef_t, texture), offsetof(colplanef_t, q3surfaceflags), offsetof(colplanef_t, normal),
		sizeof(colbrushf_t), offsetof(colbrushf_t, mins), offsetof(colbrushf_t, maxs), offsetof(colbrushf_t, markframe),
		offsetof(colbrushf_t, supercontents), offsetof(colbrushf_t, numplanes), offsetof(colbrushf_t, planes),
		offsetof(colbrushf_t, numedgedirs), offsetof(colbrushf_t, edgedirs), offsetof(colbrushf_t, numpoints),
		offsetof(colbrushf_t, points), offsetof(colbrushf_t, numtriangles), offsetof(colbrushf_t, elements),
		offsetof(colbrushf_t, texture), offsetof(colbrushf_t, q3surfaceflags), offsetof(colbrushf_t, isaabb), offsetof(colbrushf_t, hasaabbplanes),
		sizeof(colboxbrushf_t), offsetof(colboxbrushf_t, points), offsetof(colboxbrushf_t, edgedirs), offsetof(colboxbrushf_t, planes),
		offsetof(colboxbrushf_t, brush), offsetof(texture_t, currentmaterialflags),
		offsetof(model_t, TraceBox), offsetof(model_t, TraceBrush), offsetof(model_t, TraceLine), offsetof(model_t, TracePoint),
		offsetof(model_t, TraceLineAgainstSurfaces),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For the traces of model_brush.c.

cvar_t mod_q3bsp_curves_collisions;
cvar_t mod_q3bsp_optimizedtraceline;

void oracle_trace_settings(int curves, int optimized)
{
	mod_q3bsp_curves_collisions.integer = curves;
	mod_q3bsp_optimizedtraceline.integer = optimized;
}

size_t oracle_trace_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(bih_t), offsetof(bih_t, numleafs), offsetof(bih_t, leafs), offsetof(bih_t, numnodes), offsetof(bih_t, nodes),
		offsetof(bih_t, rootnode), offsetof(model_t, collision_bih), offsetof(model_t, render_bih),
		sizeof(q3mbrush_t), offsetof(q3mbrush_t, colbrushf), offsetof(model_t, brush.num_brushes), offsetof(model_t, brush.data_brushes),
		offsetof(model_t, brush.data_collisionvertex3f), offsetof(model_t, brush.data_collisionelement3i),
		offsetof(model_t, num_textures), offsetof(model_t, data_textures),
		sizeof(texture_t), offsetof(texture_t, supercontents), offsetof(texture_t, surfaceflags),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For the search trees of model_brush.c.

size_t oracle_tree_layout(size_t *out)
{
	size_t layout[] =
	{
		offsetof(model_t, firstmodelbrush), offsetof(model_t, nummodelbrushes), offsetof(model_t, submodelsurfaces_start),
		offsetof(q3mbrush_t, texture), offsetof(msurface_t, num_firstcollisiontriangle), offsetof(texture_t, basematerialflags),
		offsetof(bih_t, mins), offsetof(bih_t, maxnodes),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For what finds places in a map.

cvar_t mod_q3bsp_tracelineofsight_brushes;
cvar_t r_novis;
cvar_t r_trippy;
float mod_md3_sin[320];

void oracle_place_settings(int novis, int trippy, int brushes)
{
	r_novis.integer = novis;
	r_trippy.integer = trippy;
	mod_q3bsp_tracelineofsight_brushes.integer = brushes;
}

// For the traces through maps of Quake 1.

cvar_t mod_q1bsp_traceoutofsolid;
cvar_t mod_q1bsp_zero_hullsize_cutoff;
cvar_t sv_gameplayfix_q1bsptracelinereportstexture;
texture_t mod_q1bsp_texture_solid;
texture_t mod_q1bsp_texture_sky;
texture_t mod_q1bsp_texture_lava;
texture_t mod_q1bsp_texture_slime;
texture_t mod_q1bsp_texture_water;

// Also gives the textures different properties, and sets how bright the lights are.
void oracle_hull_settings(int out_of_solid, float cutoff, int textures, const float *brightness)
{
	mod_q1bsp_traceoutofsolid.integer = out_of_solid;
	mod_q1bsp_zero_hullsize_cutoff.value = cutoff;
	sv_gameplayfix_q1bsptracelinereportstexture.integer = textures;
	mod_q1bsp_texture_solid.surfaceflags = 1;
	mod_q1bsp_texture_sky.surfaceflags = 2;
	mod_q1bsp_texture_lava.surfaceflags = 3;
	mod_q1bsp_texture_slime.surfaceflags = 4;
	mod_q1bsp_texture_water.surfaceflags = 5;
	memcpy(r_refdef.scene.rtlightstylevalue, brightness, sizeof(r_refdef.scene.rtlightstylevalue));
}

size_t oracle_hull_layout(size_t *out)
{
	size_t layout[] =
	{
		offsetof(hull_t, clipnodes), offsetof(hull_t, planes), offsetof(hull_t, lastclipnode), offsetof(hull_t, clip_mins),
		offsetof(hull_t, clip_size), sizeof(mclipnode_t), offsetof(mclipnode_t, children), offsetof(model_t, brushq1.lightdata),
		offsetof(model_t, brush.ishlbsp), offsetof(msurface_t, lightmapinfo), sizeof(msurface_lightmapinfo_t),
		offsetof(msurface_lightmapinfo_t, texinfo), offsetof(msurface_lightmapinfo_t, styles),
		offsetof(msurface_lightmapinfo_t, samples), offsetof(msurface_lightmapinfo_t, texturemins),
		offsetof(msurface_lightmapinfo_t, extents), offsetof(mtexinfo_t, vecs), sizeof(((mtexinfo_t *)0)->vecs),
		offsetof(mnode_t, firstsurface), offsetof(mnode_t, numsurfaces), offsetof(mleaf_t, contents),
		offsetof(texture_t, basematerialflags), offsetof(texture_t, currentmaterialflags), offsetof(texture_t, currentframe),
		offsetof(texture_t, surfaceflags), offsetof(texture_t, supercontents),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// As at the start of the engine.
void oracle_fill_sine(void)
{
	int i;

	for (i = 0;i < 320;i++)
		mod_md3_sin[i] = sin(i * M_PI * 2.0f / 256.0);
}

size_t oracle_place_layout(size_t *out)
{
	size_t layout[] =
	{
		offsetof(model_t, brush.submodel), offsetof(model_t, brush.num_planes), offsetof(model_t, brush.data_planes),
		offsetof(model_t, brush.num_nodes), offsetof(model_t, brush.data_nodes), offsetof(model_t, brush.num_leafs),
		offsetof(model_t, brush.data_leafs), offsetof(model_t, brush.num_leafsurfaces), offsetof(model_t, brush.data_leafsurfaces),
		offsetof(model_t, brush.num_pvsclusters), offsetof(model_t, brush.num_pvsclusterbytes), offsetof(model_t, brush.data_pvsclusters),
		offsetof(model_t, brushq1), offsetof(model_t, brushq1.hulls), sizeof(hull_t), offsetof(hull_t, firstclipnode),
		offsetof(model_t, brushq3), offsetof(model_t, brushq3.num_lightgrid), offsetof(model_t, brushq3.data_lightgrid),
		offsetof(model_t, brushq3.num_lightgrid_isize), offsetof(model_t, brushq3.num_lightgrid_indexfromworld),
		offsetof(model_t, TraceLine), sizeof(q3dlightgrid_t), offsetof(q3dlightgrid_t, diffusergb),
		offsetof(q3dlightgrid_t, diffusepitch), offsetof(q3dlightgrid_t, diffuseyaw),
		offsetof(mleaf_t, ambient_sound_level), offsetof(msurface_t, texture),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For world.c: a program with entities and a world, which belong together.

cvar_t sv_areagrid_mingridsize;

void oracle_set_cell_size(float value)
{
	sv_areagrid_mingridsize.value = value;
}

static void program_error(const char *format, ...);

unsigned int PRVM_EDICT_NUM_ERROR(prvm_prog_t *prog, unsigned int n, const char *filename, int fileline)
{
	if (prog->error_cmd == program_error)
		program_error("bad entity %u", n);
	if (prog->error_cmd == Host_Error)
		Host_Error("bad entity %u", n);
	Con_Printf("bad entity %u\n", n); // the engine leaves with longjmp
	return 0;
}

#define FIELDS 13 // of each entity, the last one is solid

prvm_prog_t *oracle_program(int count)
{
	prvm_prog_t *prog = calloc(1, sizeof(*prog));
	edict_engineprivate_t *priv = calloc(count, sizeof(*priv));
	int i;

	prog->num_edicts = prog->max_edicts = count;
	prog->edicts = calloc(count, sizeof(*prog->edicts));
	prog->edictprivate = priv;
	prog->edictsfields.fp = calloc(count * FIELDS, sizeof(prvm_vec_t));
	memset(&prog->fieldoffsets, 0xff, sizeof(prog->fieldoffsets));
	prog->entityfields = FIELDS;
	prog->fieldoffsets.solid = FIELDS - 1;
	for (i = 0; i < count; i++)
	{
		prog->edicts[i].priv.server = priv + i;
		prog->edicts[i].fields.fp = prog->edictsfields.fp + i * FIELDS;
	}
	return prog;
}

void oracle_free_program(prvm_prog_t *prog)
{
	free(prog->edictprivate);
	free(prog->edictsfields.fp);
	free(prog->edicts);
	free(prog);
}

world_t *oracle_world(void)
{
	return calloc(1, sizeof(world_t));
}

void oracle_free_world(world_t *world)
{
	free(world);
}

size_t oracle_world_layout(size_t *out)
{
	size_t layout[] =
	{
		offsetof(world_t, mins), offsetof(world_t, maxs), offsetof(world_t, prog), offsetof(world_t, areagrid_stats_calls),
		offsetof(world_t, areagrid_stats_nodechecks), offsetof(world_t, areagrid_stats_entitychecks), offsetof(world_t, areagrid),
		offsetof(world_t, areagrid_outside), offsetof(world_t, areagrid_bias), offsetof(world_t, areagrid_size),
		offsetof(world_t, areagrid_marknumber), sizeof(link_t), offsetof(link_t, list.next), offsetof(link_t, entitynumber),
		sizeof(prvm_edict_t), offsetof(prvm_edict_t, priv), offsetof(prvm_edict_t, fields),
		offsetof(edict_engineprivate_t, areagrid), offsetof(edict_engineprivate_t, areagridmarknumber),
		offsetof(edict_engineprivate_t, areamins), offsetof(edict_engineprivate_t, areamaxs),
		offsetof(prvm_prog_t, num_edicts), offsetof(prvm_prog_t, max_edicts), offsetof(prvm_prog_t, edicts),
		offsetof(prvm_prog_t, fieldoffsets.solid),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For protocol.c: a server and its clients.

server_t sv;
client_t *host_client;

void oracle_set_protocol(int protocol)
{
	sv.protocol = (protocolversion_t)protocol;
}

client_t *oracle_client(int message_size, qbool overflow)
{
	client_t *client = calloc(1, sizeof(*client));

	client->netconnection = calloc(1, sizeof(*client->netconnection));
	client->netconnection->message.data = client->netconnection->messagedata;
	client->netconnection->message.maxsize = message_size;
	client->netconnection->message.allowoverflow = overflow;
	return client;
}

void oracle_free_client(client_t *client)
{
	free(client->netconnection);
	free(client);
}

void oracle_use_client(client_t *client)
{
	host_client = client;
}

size_t oracle_server_layout(size_t *out)
{
	size_t layout[] =
	{
		offsetof(server_t, protocol), offsetof(client_t, netconnection), offsetof(client_t, statsdeltabits),
		offsetof(client_t, stats), sizeof(((client_t *)0)->statsdeltabits), sizeof(((client_t *)0)->stats),
		offsetof(netconn_t, message), sizeof(sizebuf_t), offsetof(sizebuf_t, overflowed), offsetof(sizebuf_t, data),
		offsetof(sizebuf_t, maxsize), offsetof(sizebuf_t, cursize), offsetof(sizebuf_t, readcount), offsetof(sizebuf_t, badread),
		STAT_TOTALSECRETS, STAT_TOTALMONSTERS, STAT_SECRETS, STAT_MONSTERS, STAT_VIEWHEIGHT, STAT_VIEWZOOM,
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For sv_ents_nq.c: the program of the server. The list of programs, their texts and the settings
// for them come from the Rust version of prvm_edict.c.

#define PRVM_KNOWNSTRINGBASE 0x40000000 // also in that file

// The original has a list and settings of its own.
extern prvm_prog_t c_prvm_prog_list[PRVM_PROG_MAX];
extern cvar_t prvm_stringdebug, c_prvm_stringdebug;

// Makes a program the one of the server. Its entities get a function, a class and a baseline.
void oracle_use_program(const prvm_prog_t *prog)
{
	static char strings[] = "\0monster\0door";
	prvm_prog_t *server = &prvm_prog_list[PRVM_PROG_SERVER];

	*server = *prog;
	server->strings = strings;
	server->stringssize = sizeof(strings);
	server->fieldoffsets.SendEntity = 0;
	server->fieldoffsets.classname = 1;
	server->fieldoffsets.origin = 2;
	server->fieldoffsets.velocity = 5;
	server->fieldoffsets.view_ofs = 8;
}

void oracle_set_entity(int number, int send, int classname, const entity_state_t *baseline)
{
	prvm_prog_t *prog = SVVM_prog;
	prvm_edict_t *edict = prog->edicts + number;

	PRVM_serveredictfunction(edict, SendEntity) = send;
	PRVM_serveredictstring(edict, classname) = classname;
	edict->priv.server->baseline = *baseline;
}

size_t oracle_server_program_layout(size_t *out)
{
	size_t layout[] =
	{
		PRVM_PROG_SERVER, offsetof(prvm_prog_t, fieldoffsets.SendEntity), offsetof(prvm_prog_t, fieldoffsets.classname),
		offsetof(edict_engineprivate_t, baseline), offsetof(edict_engineprivate_t, skeleton),
		offsetof(prvm_prog_t, fieldoffsets.angles), offsetof(prvm_prog_t, fieldoffsets.enemy),
		offsetof(prvm_prog_t, fieldoffsets.flags), offsetof(prvm_prog_t, fieldoffsets.goalentity),
		offsetof(prvm_prog_t, fieldoffsets.groundentity), offsetof(prvm_prog_t, fieldoffsets.ideal_yaw),
		offsetof(prvm_prog_t, fieldoffsets.maxs), offsetof(prvm_prog_t, fieldoffsets.mins),
		offsetof(prvm_prog_t, fieldoffsets.origin), offsetof(prvm_prog_t, fieldoffsets.movetype), offsetof(prvm_prog_t, globaloffsets),
		offsetof(prvm_prog_t, globaloffsets.self), offsetof(prvm_prog_t, globals), offsetof(prvm_prog_t, argc),
		offsetof(prvm_prog_t, error_cmd), OFS_RETURN, OFS_PARM0,
		offsetof(prvm_prog_t, fieldoffsets.velocity), offsetof(prvm_prog_t, fieldoffsets.view_ofs),
		offsetof(prvm_prog_t, fieldoffsets.deadflag), offsetof(prvm_prog_t, fieldoffsets.message),
		offsetof(prvm_prog_t, globaloffsets.intermission_running), offsetof(prvm_prog_t, globaloffsets.killed_monsters),
		offsetof(prvm_prog_t, globaloffsets.total_monsters), offsetof(prvm_prog_t, entityfields),
		offsetof(prvm_prog_t, stringbuffersarray),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For sv_ents4.c.

size_t oracle_database4_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(entityframe4_database_t), offsetof(entityframe4_database_t, referenceframenum),
		offsetof(entityframe4_database_t, commit), sizeof(entity_database4_commit_t),
		offsetof(entity_database4_commit_t, numentities), offsetof(entity_database4_commit_t, entity),
		offsetof(entityframe4_database_t, currentcommit), offsetof(entityframe4_database_t, currententitynumber),
		offsetof(entityframe4_database_t, latestframenumber),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// Files that a test makes up. Each thread has its own.

static _Thread_local struct { char name[160]; const unsigned char *data; size_t size; } files[8];

// Without data, there is no such file.
void oracle_set_file(const char *name, const unsigned char *data, size_t size)
{
	int i;

	for (i = 0;i < 8 && strcmp(files[i].name, name);i++)
		;
	if (i == 8)
		for (i = 0;i < 8 && files[i].data;i++)
			;
	if (i == 8)
		abort(); // too many at the same time
	dp_strlcpy(files[i].name, name, sizeof(files[i].name));
	files[i].data = data;
	files[i].size = size;
}

static int find_file(const char *name, qbool quiet)
{
	int i;

	Con_Printf("file %s%s\n", name, quiet ? " quietly" : "");
	for (i = 0;i < 8;i++)
		if (files[i].data && !strcmp(files[i].name, name))
			return i;
	return -1;
}

// For snd_wav.c.

mempool_t *snd_mempool = (mempool_t *)&pools[1];
cvar_t developer_loading;
qbool mem_bigendian;
static _Thread_local const unsigned char *file_data;
static _Thread_local size_t file_size;

// The file that FS_LoadFile finds, whatever its name. Null if there is none.
void oracle_set_sound_file(const unsigned char *data, size_t size)
{
	file_data = data;
	file_size = size;
}

void oracle_set_loading_messages(int value)
{
	developer_loading.integer = value;
}

unsigned char *FS_LoadFile(const char *path, mempool_t *pool, qbool quiet, fs_offset_t *filesizepointer)
{
	int i;
	unsigned char *data;

	if (file_data)
	{
		// Some space behind the file, so that both versions find the same there.
		data = (unsigned char *)Mem_Alloc(pool, file_size + 64);
		memcpy(data, file_data, file_size);
		if (filesizepointer)
			*filesizepointer = file_size;
		return data;
	}
	i = find_file(path, quiet);

	if (filesizepointer)
		*filesizepointer = i < 0 ? 0 : files[i].size;
	if (i < 0)
		return NULL;
	data = _Mem_Alloc(pool, NULL, files[i].size + 1, 16, __FILE__, __LINE__);
	memcpy(data, files[i].data, files[i].size);
	data[files[i].size] = 0;
	return data;
}

struct qfile_s
{
	const unsigned char *data;
	fs_offset_t size;
	fs_offset_t position;
	qbool recorded; // written by cap_avi.c
	int pushed; // one more than a byte that is read again
};

static _Thread_local int open_files;

int oracle_open_files(void)
{
	return open_files;
}

qfile_t *FS_OpenVirtualFile(const char *filepath, qbool quiet)
{
	int i = find_file(filepath, quiet);
	qfile_t *file;

	if (i < 0)
		return NULL;
	file = malloc(sizeof(*file));
	file->data = files[i].data;
	file->size = files[i].size;
	file->position = 0;
	file->recorded = false;
	file->pushed = 0;
	open_files++;
	return file;
}

int FS_Close(qfile_t *file)
{
	free(file);
	open_files--;
	return 0;
}

fs_offset_t FS_FileSize(qfile_t *file)
{
	return file->size;
}

static int seek_video(qfile_t *file, fs_offset_t offset, int whence);

int FS_Seek(qfile_t *file, fs_offset_t offset, int whence)
{
	if (file->recorded)
		return seek_video(file, offset, whence);
	if (whence == SEEK_CUR)
		offset += file->position;
	else if (whence != SEEK_SET)
		abort();
	if (offset < 0 || offset > file->size)
		return -1;
	file->position = offset;
	return 0;
}

fs_offset_t FS_Read(qfile_t *file, void *buffer, size_t buffersize)
{
	size_t left = file->size - file->position;

	if (buffersize > left)
		buffersize = left;
	memcpy(buffer, file->data + file->position, buffersize);
	file->position += buffersize;
	return buffersize;
}

int FS_Getc(qfile_t *file)
{
	unsigned char c;
	int pushed = file->pushed;

	file->pushed = 0;
	return pushed ? pushed - 1 : FS_Read(file, &c, 1) == 1 ? c : EOF;
}

int FS_UnGetc(qfile_t *file, unsigned char c)
{
	if (file->pushed)
		return EOF;
	file->pushed = c + 1;
	return c;
}

// For wad.c.

client_static_t cls = {.permanentmempool = (mempool_t *)&pools[1]};

// For palette.c.

void oracle_set_arguments(int count, const char **arguments)
{
	sys.argc = count;
	sys.argv = arguments;
}

void oracle_change_text(cvar_t *variable, const char *text)
{
	variable->string = text;
}

// For meshqueue.c.

cvar_t r_transparent_useplanardistance;
cvar_t r_transparent_sortarraysize;
cvar_t r_transparent_sortmindist;
cvar_t r_transparent_sortmaxdist;

void oracle_change_value(cvar_t *variable, float value);

void Cvar_SetValueQuick(cvar_t *variable, float value)
{
	Con_Printf("%s to %f\n", variable->name ? variable->name : variable == &r_transparent_sortarraysize ? "size" : variable == &r_transparent_sortmindist ? "nearest" : "farthest", value);
	oracle_change_value(variable, value);
}

void oracle_set_sorting(int planar, int size, int nearest, int farthest)
{
	oracle_change_setting(&r_transparent_useplanardistance, planar);
	oracle_change_setting(&r_transparent_sortarraysize, size);
	oracle_change_setting(&r_transparent_sortmindist, nearest);
	oracle_change_setting(&r_transparent_sortmaxdist, farthest);
}

void oracle_set_view(const float *origin, const float *forward)
{
	VectorCopy(origin, r_refdef.view.origin);
	VectorCopy(forward, r_refdef.view.forward);
}

// Calls a function that may leave with Host_Error. Returns whether it did.
qbool oracle_catch_call(void (*call)(void))
{
	if (setjmp(abortframe))
		return true;
	call();
	return false;
}

// The same with something for the function.
qbool oracle_catch_with(void (*call)(void *), void *data)
{
	if (setjmp(abortframe))
		return true;
	call(data);
	return false;
}

size_t oracle_memory_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(memheader_t), offsetof(memheader_t, list), offsetof(memheader_t, pool), offsetof(memheader_t, size),
		offsetof(memheader_t, filename), offsetof(memheader_t, fileline), offsetof(memheader_t, sentinel),
		sizeof(mempool_t), offsetof(mempool_t, chain), offsetof(mempool_t, flags), offsetof(mempool_t, totalsize),
		offsetof(mempool_t, realsize), offsetof(mempool_t, lastchecksize), offsetof(mempool_t, next), offsetof(mempool_t, parent),
		offsetof(mempool_t, filename), offsetof(mempool_t, fileline), offsetof(mempool_t, name), offsetof(mempool_t, sentinel2),
		sizeof(memexpandablearray_t), offsetof(memexpandablearray_t, numrecordsperarray), offsetof(memexpandablearray_t, arrays),
		sizeof(memexpandablearray_array_t), offsetof(memexpandablearray_array_t, numflaggedrecords),
		POOLNAMESIZE, POOLFLAG_TEMP, CF_READONLY, alignof(max_align_t),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

size_t oracle_queue_layout(size_t *out)
{
	size_t layout[] =
	{
		offsetof(r_refdef_t, view.origin), offsetof(r_refdef_t, view.forward), MESHQUEUE_TRANSPARENT_BATCHSIZE,
		TRANSPARENTSORT_SKY, TRANSPARENTSORT_DISTANCE, TRANSPARENTSORT_HUD, sizeof(dptransparentsortcategory_t),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

size_t oracle_sound_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(sfx_t), offsetof(sfx_t, next), offsetof(sfx_t, memsize), offsetof(sfx_t, format),
		offsetof(sfx_t, flags), offsetof(sfx_t, loopstart), offsetof(sfx_t, total_length), offsetof(sfx_t, fetcher),
		offsetof(sfx_t, fetcher_data), offsetof(sfx_t, volume_mult), offsetof(sfx_t, volume_peak),
		sizeof(snd_format_t), offsetof(snd_format_t, width), offsetof(snd_format_t, channels),
		sizeof(channel_t), offsetof(channel_t, basevolume), offsetof(channel_t, flags), offsetof(channel_t, entnum),
		offsetof(channel_t, entchannel), offsetof(channel_t, origin), offsetof(channel_t, distfade),
		offsetof(channel_t, fetcher_data), offsetof(channel_t, prologic_invert), offsetof(channel_t, basespeed),
		offsetof(channel_t, mixspeed), offsetof(channel_t, volume), offsetof(channel_t, position),
		sizeof(snd_fetcher_t), offsetof(snd_fetcher_t, getsamplesfloat), offsetof(snd_fetcher_t, stopchannel),
		offsetof(snd_fetcher_t, freesfx),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For mixing sounds. All of this is the same for all threads.

client_state_t cl;
channel_t channels[MAX_CHANNELS];
unsigned int total_channels;
static snd_ringbuffer_t renderbuffer;
snd_ringbuffer_t *snd_renderbuffer = &renderbuffer;
extern speakerlayout_t snd_speakerlayout;
speakerlayout_t snd_speakerlayout;
qbool snd_usethreadedmixing;
extern cvar_t snd_softclip;
cvar_t snd_softclip;
cvar_t snd_waterfx;
static unsigned int stopped_channels[64], stopped;
static portable_sampleframe_t captured_frames[PAINTBUFFER_SIZE * 8];
static size_t captured;

// Modules for snd_mem.c are made up in this file.
#undef XMP_LoadModFile
#define XMP_LoadModFile oracle_load_module
qbool oracle_load_module(const char *filename, sfx_t *sfx);
#include "../../bridge.c"

channel_t *oracle_channels(unsigned int count)
{
	total_channels = count;
	return channels;
}

void oracle_set_output(const snd_format_t *format, const speakerlayout_t *layout)
{
	renderbuffer.format = *format;
	snd_speakerlayout = *layout;
}

void oracle_set_effects(int softclip, float waterfx, qbool threaded, qbool capture)
{
	snd_softclip.integer = softclip;
	snd_waterfx.value = waterfx;
	snd_usethreadedmixing = threaded;
	cls.capturevideo.active = capture;
}

void oracle_set_underwater(qbool underwater, double frametime)
{
	cl.view_underwater = underwater;
	cl.realframetime = frametime;
}

void S_StopChannel(unsigned int channel_ind, qbool lockmutex, qbool freesfx)
{
	if (lockmutex && freesfx) // from dpvsimpledecode.c
	{
		Con_Printf("stop channel %u\n", channel_ind);
		return;
	}
	if (lockmutex || freesfx || stopped >= 64)
		abort();
	stopped_channels[stopped++] = channel_ind;
	channels[channel_ind].sfx = NULL;
}

// The channels that were stopped since the last call.
unsigned int oracle_stopped(unsigned int *out)
{
	unsigned int count = stopped;

	memcpy(out, stopped_channels, count * sizeof(*out));
	stopped = 0;
	return count;
}

void SCR_CaptureVideo_SoundFrame(const portable_sampleframe_t *paintbuffer, size_t length)
{
	if (captured + length > sizeof(captured_frames) / sizeof(captured_frames[0]))
		abort();
	memcpy(captured_frames + captured, paintbuffer, length * sizeof(*paintbuffer));
	captured += length;
}

// The sound of the video since the last call.
const portable_sampleframe_t *oracle_captured(size_t *length)
{
	*length = captured;
	captured = 0;
	return captured_frames;
}

size_t oracle_mixer_layout(size_t *out)
{
	size_t layout[] =
	{
		PAINTBUFFER_SIZE, sizeof(portable_sampleframe_t), offsetof(snd_ringbuffer_t, format),
		sizeof(listener_t), offsetof(listener_t, channel_unswapped), offsetof(listener_t, yawangle),
		offsetof(listener_t, dotscale), offsetof(listener_t, dotbias), offsetof(listener_t, ambientvolume),
		sizeof(speakerlayout_t), offsetof(speakerlayout_t, name), offsetof(speakerlayout_t, channels),
		offsetof(speakerlayout_t, listeners), sizeof(snd_ringbuffer_t), offsetof(snd_ringbuffer_t, ring),
		offsetof(snd_ringbuffer_t, maxframes), offsetof(snd_ringbuffer_t, startframe), offsetof(snd_ringbuffer_t, endframe),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For sv_move.c: a server with a landscape of steps, cliffs and water, and entities that walk there.

cvar_t sv_stepheight;
cvar_t sv_gameplayfix_nostepmoveonsteepslopes;
extern cvar_t collision_extendmovelength; // of the original collision.c
extern cvar_t replaced_extendmovelength __asm__("collision_extendmovelength"); // of its replacement
static struct { unsigned int seed; unsigned int links; int surprises; qbool quiet; qbool worldonly; } landscape;

#define WALKER_FIELDS 21
#define WALKER_SELF 40

static void walk_error(const char *format, ...)
{
	char text[256];
	va_list args;

	va_start(args, format);
	vsnprintf(text, sizeof(text), format, args);
	va_end(args);
	Con_Printf("error: %s\n", text);
	longjmp(abortframe, 1);
}

// Makes a program with up to 16 entities the one of the server.
prvm_prog_t *oracle_walkers(int count, prvm_vec_t *fields, prvm_vec_t *globals)
{
	static prvm_edict_t edicts[16];
	static edict_engineprivate_t priv[16];
	prvm_prog_t *prog = SVVM_prog;
	int i;

	memset(prog, 0, sizeof(*prog));
	memset(&prog->fieldoffsets, 0xff, sizeof(prog->fieldoffsets));
	memset(&prog->globaloffsets, 0xff, sizeof(prog->globaloffsets));
	prog->num_edicts = prog->max_edicts = count;
	prog->edicts = edicts;
	prog->edictprivate = priv;
	prog->edictsfields.fp = fields;
	prog->entityfields = WALKER_FIELDS;
	prog->globals.fp = globals;
	prog->numglobals = WALKER_SELF + 1;
	prog->argc = 1;
	prog->error_cmd = walk_error;
	prog->globaloffsets.self = WALKER_SELF;
	prog->fieldoffsets.angles = 0;
	prog->fieldoffsets.enemy = 3;
	prog->fieldoffsets.flags = 4;
	prog->fieldoffsets.goalentity = 5;
	prog->fieldoffsets.groundentity = 6;
	prog->fieldoffsets.ideal_yaw = 7;
	prog->fieldoffsets.maxs = 8;
	prog->fieldoffsets.mins = 11;
	prog->fieldoffsets.origin = 14;
	prog->fieldoffsets.yaw_speed = 17;
	prog->fieldoffsets.movetype = 18;
	prog->fieldoffsets.owner = 19;
	prog->fieldoffsets.clipgroup = 20;
	for (i = 0; i < count; i++)
	{
		edicts[i].priv.server = priv + i;
		edicts[i].fields.fp = fields + i * WALKER_FIELDS;
	}
	return prog;
}

void oracle_set_argument_count(int count)
{
	SVVM_prog->argc = count;
}

prvm_edict_t *oracle_walker(int number)
{
	return SVVM_prog->edicts + number;
}

// Puts an entity into the world, as SV_LinkEdict would do.
static void walker_area(prvm_edict_t *ent)
{
	prvm_prog_t *prog = SVVM_prog;

	VectorAdd(PRVM_serveredictvector(ent, origin), PRVM_serveredictvector(ent, mins), ent->priv.server->areamins);
	VectorAdd(PRVM_serveredictvector(ent, origin), PRVM_serveredictvector(ent, maxs), ent->priv.server->areamaxs);
}

// Starts anew. After a few calls of SV_LinkEdict the game changes something, if there are surprises.
void oracle_landscape(unsigned int seed, float stepheight, int nosteepslopes, int surprises, qbool quiet)
{
	int i;

	landscape.seed = seed;
	landscape.worldonly = false;
	landscape.links = 0;
	landscape.surprises = surprises;
	landscape.quiet = quiet;
	sv_stepheight.value = stepheight;
	sv_gameplayfix_nostepmoveonsteepslopes.integer = nosteepslopes;
	collision_extendmovelength.value = replaced_extendmovelength.value = 16;
	for (i = 0; i < SVVM_prog->num_edicts; i++)
		walker_area(SVVM_prog->edicts + i);
}

static unsigned int landscape_hash(unsigned int a, unsigned int b)
{
	unsigned int h = landscape.seed ^ (a * 0x9e3779b1u) ^ (b * 0x85ebca77u);

	h = (h ^ (h >> 15)) * 0x2c1b3c6du;
	h = (h ^ (h >> 12)) * 0x297a2d39u;
	return h ^ (h >> 15);
}

// 0 for numbers that don't fit.
static int landscape_whole(double x)
{
	return fabs(x) < 1e9 ? (int)x : 0;
}

static unsigned int landscape_cell(const double *point)
{
	return landscape_hash(landscape_whole(floor(point[0] / 48)), landscape_whole(floor(point[1] / 48)));
}

static double landscape_height(const double *point)
{
	static const double heights[8] = {0, 0, 0, 8, 16, 18.5, 70, -300};

	// Some are parts of the map that can move.
	return landscape.worldonly && landscape_cell(point) & 64 ? 0 : heights[landscape_cell(point) & 7];
}

static double landscape_ground(const double *point, const vec3_t mins, const vec3_t maxs)
{
	double ground = -1000, corner[2], height;
	int i;

	for (i = 0; i < 4; i++)
	{
		corner[0] = point[0] + (i & 1 ? maxs[0] : mins[0]);
		corner[1] = point[1] + (i & 2 ? maxs[1] : mins[1]);
		height = landscape_height(corner);
		ground = max(ground, height);
	}
	return ground;
}

int SV_GenericHitSuperContentsMask(const prvm_edict_t *ent)
{
	return 0x1000 + (int)(ent - SVVM_prog->edicts);
}

// Something liquid is up to 40 in some cells, and the sky in others.
int SV_PointSuperContents(const vec3_t point)
{
	static const int liquids[] = {SUPERCONTENTS_WATER, SUPERCONTENTS_SLIME, SUPERCONTENTS_LAVA, SUPERCONTENTS_SKY};
	double p[3];

	VectorCopy(point, p);
	if (!landscape.quiet)
		Con_Printf("contents %a %a %a\n", point[0], point[1], point[2]);
	if (p[2] < landscape_height(p))
		return landscape_cell(p) & 16 ? SUPERCONTENTS_SOLID : SUPERCONTENTS_BODY;
	return p[2] < 40 && landscape_cell(p) & 32 ? liquids[landscape_cell(p) >> 6 & 3] : 0;
}

static void landscape_print(const vec3_t start, const vec3_t mins, const vec3_t maxs, const vec3_t end, int type, int entity, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask, float extend)
{
	Con_Printf("trace %a %a %a, %a %a %a, %a %a %a, %a %a %a, %i %i %x %i %i %a\n",
		start[0], start[1], start[2], mins[0], mins[1], mins[2], maxs[0], maxs[1], maxs[2], end[0], end[1], end[2],
		type, entity, hitsupercontentsmask, skipsupercontentsmask, skipmaterialflagsmask, extend);
}

static trace_t landscape_trace(const vec3_t start, const vec3_t mins, const vec3_t maxs, const vec3_t end, int type)
{
	static const float normals[4] = {1, 0.75f, 0.5f, 0.25f};
	trace_t trace;
	double from[3], to[3], ground;
	unsigned int cell;

	landscape.worldonly = type == MOVE_WORLDONLY;
	VectorCopy(start, from);
	VectorCopy(end, to);
	memset(&trace, 0, sizeof(trace));
	trace.fraction = 1;
	VectorCopy(to, trace.endpos);
	if (from[2] + mins[2] < landscape_ground(from, mins, maxs))
	{
		// Sometimes it gets further from there, or the way out isn't straight up.
		cell = landscape_cell(from);
		trace.startsolid = true;
		trace.startsupercontents = cell & 128 ? 0x1000 : 0x2000;
		trace.bmodelstartsolid = !landscape.worldonly && cell & 64;
		trace.worldstartsolid = !trace.bmodelstartsolid;
		trace.startdepth = from[2] + mins[2] - landscape_ground(from, mins, maxs);
		trace.startdepthnormal[0] = cell & 256 ? 0.6 : 0;
		trace.startdepthnormal[1] = cell & 512 ? -0.3 : 0;
		trace.startdepthnormal[2] = cell & 1024 ? 1 : 0.8;
		trace.fraction = cell & 0x3800 ? 1 : 0;
		if (!trace.fraction)
			VectorCopy(from, trace.endpos);
	}
	else if (to[2] + mins[2] < (ground = landscape_ground(to, mins, maxs)))
	{
		if (from[0] == to[0] && from[1] == to[1])
			trace.fraction = (from[2] + mins[2] - ground) / (from[2] - to[2]);
		else
			trace.fraction = 0.5;
		VectorLerp(from, trace.fraction, to, trace.endpos);
	}
	landscape.worldonly = false;
	if (trace.fraction < 1)
	{
		trace.plane.normal[2] = normals[landscape_cell(to) >> 8 & 3];
		trace.ent = SVVM_prog->edicts + (landscape_cell(to) >> 10) % SVVM_prog->num_edicts;
	}
	return trace;
}

trace_t SV_TraceBox(const vec3_t start, const vec3_t mins, const vec3_t maxs, const vec3_t end, int type, prvm_edict_t *passedict, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask, float extend)
{
	if (!landscape.quiet)
		landscape_print(start, mins, maxs, end, type, passedict - SVVM_prog->edicts, hitsupercontentsmask, skipsupercontentsmask, skipmaterialflagsmask, extend);
	return landscape_trace(start, mins, maxs, end, type);
}

trace_t SV_TraceLine(const vec3_t start, const vec3_t end, int type, prvm_edict_t *passedict, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask, float extend)
{
	return SV_TraceBox(start, vec3_origin, vec3_origin, end, type, passedict, hitsupercontentsmask, skipsupercontentsmask, skipmaterialflagsmask, extend);
}

static qbool quiet_links;
static const prvm_prog_t *linking; // for entities that aren't in the landscape

void SV_LinkEdict(prvm_edict_t *ent)
{
	prvm_prog_t *prog = SVVM_prog;

	if (linking)
	{
		if (!quiet_links)
			Con_Printf("link %i\n", (int)(ent - linking->edicts));
		return;
	}

	if (!landscape.quiet)
		Con_Printf("link %i at %a %a %a\n", (int)(ent - prog->edicts),
			PRVM_serveredictvector(ent, origin)[0], PRVM_serveredictvector(ent, origin)[1], PRVM_serveredictvector(ent, origin)[2]);
	walker_area(ent);
}

void SV_LinkEdict_TouchAreaGrid(prvm_edict_t *ent)
{
	prvm_prog_t *prog = SVVM_prog;
	unsigned int chance = landscape_hash(++landscape.links, 12345);

	if (!landscape.quiet)
		Con_Printf("touch %i\n", (int)(ent - prog->edicts));
	if (!landscape.surprises || chance % landscape.surprises)
		return;
	switch (chance >> 16 & 7)
	{
	case 0:
		PRVM_serveredictvector(ent, origin)[chance >> 20 & 1] += 7.5f;
		break;
	case 1:
		PRVM_serveredictfloat(ent, flags) = landscape_whole(PRVM_serveredictfloat(ent, flags)) ^ (1 << (chance >> 20 & 1));
		break;
	case 2:
		PRVM_serveredictfloat(ent, flags) = landscape_whole(PRVM_serveredictfloat(ent, flags)) ^ FL_PARTIALGROUND;
		break;
	case 3:
		PRVM_serveredictedict(ent, enemy) = (chance >> 20) % prog->num_edicts;
		break;
	case 4:
		PRVM_serveredictfloat(ent, ideal_yaw) += 90;
		break;
	case 5:
		PRVM_serveredictvector(ent, maxs)[2] += 1;
		break;
	case 6:
		PRVM_serverglobaledict(self) = (chance >> 20) % prog->num_edicts;
		break;
	default:
		walk_error("in the code of the game");
	}
}

void VM_changeyaw(prvm_prog_t *prog)
{
	prvm_edict_t *ent = PRVM_PROG_TO_EDICT(PRVM_serverglobaledict(self));
	float *angle = &PRVM_serveredictvector(ent, angles)[1];
	float move = PRVM_serveredictfloat(ent, ideal_yaw) - *angle;
	float speed = PRVM_serveredictfloat(ent, yaw_speed);

	if (!landscape.quiet)
		Con_Printf("turn %i from %a to %a\n", (int)(ent - prog->edicts), *angle, PRVM_serveredictfloat(ent, ideal_yaw));
	*angle = ANGLEMOD(*angle + bound(-speed, move, speed));
}

// For phys.c, in the same landscape.

const char *oracle_forced_game; // null, as in a build without FORCEGAME
#define FORCEGAME oracle_forced_game
#define Mem_Size oracle_memory_size
#include "../../bridge_common.c"
#undef Mem_Size

cvar_t sv_gameplayfix_nudgeoutofsolid_separation;
cvar_t cl_gameplayfix_nudgeoutofsolid_separation;
static model_t stuck_worlds[2];

// The world of the client is the landscape, too.
void Mod_CollisionBIH_TraceBox(model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, struct trace_s *trace, const vec3_t start, const vec3_t boxmins, const vec3_t boxmaxs, const vec3_t end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	*trace = landscape_trace(start, boxmins, boxmaxs, end, MOVE_NOMONSTERS);
}

// Does the same, but isn't known for being exact.
static void hulls_trace_box(model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, struct trace_s *trace, const vec3_t start, const vec3_t boxmins, const vec3_t boxmaxs, const vec3_t end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	*trace = landscape_trace(start, boxmins, boxmaxs, end, MOVE_NOMONSTERS);
}

static void landscape_trace_line(model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, struct trace_s *trace, const vec3_t start, const vec3_t end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	*trace = landscape_trace(start, vec3_origin, vec3_origin, end, MOVE_NOMONSTERS);
}

static void landscape_trace_point(model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, struct trace_s *trace, const vec3_t start, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	*trace = landscape_trace(start, vec3_origin, vec3_origin, start, MOVE_NOMONSTERS);
}

// Things of the client that are everywhere. A door prints when something is traced against
// it, and what hits the player is stuck.
static void touch_door(void);

static void everywhere_trace_box(model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, struct trace_s *trace, const vec3_t start, const vec3_t boxmins, const vec3_t boxmaxs, const vec3_t end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	touch_door();
}

static void everywhere_trace_line(model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, struct trace_s *trace, const vec3_t start, const vec3_t end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	touch_door();
}

static void everywhere_trace_point(model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, struct trace_s *trace, const vec3_t start, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	touch_door();
}

static model_t door = {.TraceBox = everywhere_trace_box, .TraceLine = everywhere_trace_line, .TracePoint = everywhere_trace_point};
static scoreboard_t scores[MAX_SCOREBOARD];
static int map_models[256];

static void things_everywhere(qbool exist)
{
	free(cl.entities);
	free(cl.entities_active);
	cl.entities = calloc(3, sizeof(entity_t));
	cl.entities_active = calloc(MAX_EDICTS, 1);
	cl.max_entities = cl.num_entities = 3;
	cl.scores = scores;
	cl.brushmodel_entities = map_models;
	cl.playerentity = 0;
	cl.num_brushmodel_entities = cl.maxclients = exist;
	if (!exist)
		return;
	memcpy(scores[0].name, "player", 7);
	cl.entities_active[1] = true;
	map_models[0] = 2;
	cl.entities[1].render.matrix = cl.entities[2].render.matrix = cl.entities[2].render.inversematrix = identitymatrix;
	cl.entities[2].render.model = &door;
	VectorSet(cl.playerstandmins, -1e9f, -1e9f, -1e9f);
	VectorSet(cl.playerstandmaxs, 1e9f, 1e9f, 1e9f);
	VectorCopy(cl.playerstandmins, cl.entities[2].render.mins);
	VectorCopy(cl.playerstandmaxs, cl.entities[2].render.maxs);
	CLVM_prog->num_edicts = max(CLVM_prog->num_edicts, 1);
	World_SetSize(&cl.world, "everywhere", cl.playerstandmins, cl.playerstandmaxs, CLVM_prog); // to count searches
}

difftest_t difftest;
static model_t blast_world;
static void blast_options(int type, qbool ignored, float extend, int startsupercontents);
static unsigned int searches; // in the client's world, up to the last trace

void Difftest_WriteTrace(difftest_side_t side, const trace_t *trace, const vec3_t start, const vec3_t mins, const vec3_t maxs, const vec3_t end, int type, prvm_edict_t *passedict, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask, float extend)
{
	if (side != DIFFTEST_CLIENT)
		abort();
	if (cl.worldmodel == &blast_world)
	{
		blast_options(type, passedict != NULL, extend, trace->startsupercontents);
		return;
	}
	landscape_print(start, mins, maxs, end, type, passedict ? passedict - CLVM_prog->edicts : -1, hitsupercontentsmask, skipsupercontentsmask, skipmaterialflagsmask, extend);
	Con_Printf("client: %a in %x, %i searches\n", trace->fraction, trace->startsupercontents, (int)(cl.world.areagrid_stats_calls - searches));
	searches = cl.world.areagrid_stats_calls;
}

// The worlds of the server and the client: 0 for none, 1 for one with exact traces, 2 with hulls.
void oracle_stuck_worlds(int server, int client, int clipnodes, float server_separation, float client_separation)
{
	stuck_worlds[0].TraceBox = server == 1 ? Mod_CollisionBIH_TraceBox : NULL;
	stuck_worlds[1].TraceBox = client == 1 ? Mod_CollisionBIH_TraceBox : hulls_trace_box;
	stuck_worlds[1].TraceLine = landscape_trace_line;
	stuck_worlds[1].TracePoint = landscape_trace_point;
	stuck_worlds[0].brushq1.numclipnodes = clipnodes;
	sv.worldmodel = server ? &stuck_worlds[0] : NULL;
	cl.worldmodel = client ? &stuck_worlds[1] : NULL;
	sv_gameplayfix_nudgeoutofsolid_separation.value = server_separation;
	cl_gameplayfix_nudgeoutofsolid_separation.value = client_separation;
	difftest.state = !landscape.quiet;
	things_everywhere(!landscape.quiet);
}

// Gives the program of the server to another one, too, and returns that.
prvm_prog_t *oracle_share_program(int number)
{
	prvm_prog_list[number] = *SVVM_prog;
	prvm_prog_list[number].name = "menu";
	return &prvm_prog_list[number];
}

void Sys_Error(const char *error, ...)
{
	va_list args;
	char text[256];

	va_start(args, error);
	vsnprintf(text, sizeof(text), error, args);
	va_end(args);
	walk_error("system: %s", text);
	abort();
}

// For sv_ents_csqc.c: a server whose game sends entities itself.

server_static_t svs;
cvar_t sv_sendentities_csqc_randomize_order;
static struct { unsigned int seed; unsigned int calls; int space; int surprises; qbool quiet; sizebuf_t *message; prvm_vec_t globals[48]; } game;

// Two clients. The server works on the second.
client_t *oracle_clients(void)
{
	client_t *clients = calloc(2, sizeof(client_t));
	int i;

	for (i = 0; i < NUM_CSQCENTITYDB_FRAMES; i++)
		clients[1].csqcentityframehistory[i].framenum = -1;
	clients[1].csqcentityframe_lastreset = -1;
	return clients;
}

void oracle_free_clients(client_t *clients)
{
	free(clients);
}

static unsigned int game_chance(void)
{
	unsigned int h = game.seed ^ (++game.calls * 0x9e3779b1u);

	h = (h ^ (h >> 15)) * 0x2c1b3c6du;
	h = (h ^ (h >> 12)) * 0x297a2d39u;
	return h ^ (h >> 15);
}

// What SendEntity does: writes something, or refuses. If there are surprises, it sometimes changes others.
static void game_execute(prvm_prog_t *prog, func_t function, const char *errormessage)
{
	unsigned int chance = game_chance(), other = game_chance() % prog->max_edicts;
	client_t *client = svs.clients + 1;
	unsigned int i;

	if (!game.quiet)
		Con_Printf("execute %i for %i to %i flags %a, overflow %i, or %s", function, PRVM_serverglobaledict(self), PRVM_G_INT(OFS_PARM0), PRVM_G_FLOAT(OFS_PARM1), game.message->allowoverflow, errormessage);
	for (i = chance >> 8 & game.space; i > 0; i--)
		MSG_WriteByte(game.message, i);
	PRVM_G_FLOAT(OFS_RETURN) = chance & 7 ? 1 : 0;
	if (!game.surprises || (chance >> 16) % game.surprises)
		return;
	switch (chance & 7)
	{
	case 0:
	case 1:
		client->csqcentitysendflags[other] |= 5;
		break;
	case 2:
		PRVM_serveredictfunction(prog->edicts + other, SendEntity) = 0;
		client->csqcentitysendflags[other] = 0xFFFFFF;
		break;
	case 3:
	case 4:
		if (prog->num_edicts < prog->max_edicts)
			prog->num_edicts++;
		break;
	case 5:
		client->csqcentityscope[other] ^= SCOPE_ASSUMED_EXISTING;
		break;
	default:
		walk_error("in SendEntity");
	}
}

// Uses the program from oracle_use_program.
void oracle_share(client_t *clients, sizebuf_t *message, unsigned int seed, int count, int maxclients, int randomize, int space, int surprises, qbool quiet)
{
	prvm_prog_t *prog = SVVM_prog;

	game.seed = seed;
	game.calls = 0;
	game.space = space;
	game.surprises = surprises;
	game.quiet = quiet;
	game.message = message;
	memset(game.globals, 0, sizeof(game.globals));
	prog->num_edicts = count;
	prog->globals.fp = game.globals;
	prog->numglobals = sizeof(game.globals) / sizeof(game.globals[0]);
	prog->globaloffsets.self = WALKER_SELF;
	prog->ExecuteProgram = game_execute;
	svs.clients = clients;
	svs.maxclients = maxclients;
	sv.writeentitiestoclient_clientnumber = 1;
	sv.writeentitiestoclient_cliententitynumber = 3;
	sv_sendentities_csqc_randomize_order.integer = randomize;
}

// How many entities there are, and which of them the game sends itself.
int oracle_shared(int *send)
{
	prvm_prog_t *prog = SVVM_prog;
	int i;

	for (i = 0; i < prog->max_edicts; i++)
		send[i] = PRVM_serveredictfunction(prog->edicts + i, SendEntity);
	return prog->num_edicts;
}

size_t oracle_shared_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(client_t), offsetof(client_t, csqcnumedicts), offsetof(client_t, csqcentityscope), offsetof(client_t, csqcentitysendflags),
		offsetof(client_t, csqcentityframehistory), offsetof(client_t, csqcentityframehistory_next),
		offsetof(client_t, csqcentityframe_lastreset), sizeof(csqcentityframedb_t), offsetof(csqcentityframedb_t, num),
		offsetof(csqcentityframedb_t, entno), offsetof(csqcentityframedb_t, sendflags), OFS_PARM1,
		SCOPE_WANTREMOVE, SCOPE_WANTUPDATE, SCOPE_EXISTED_ONCE, SCOPE_ASSUMED_EXISTING,
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For sv_ents.c: a server that chooses what a client sees.

cvar_t sv_cullentities_stats;
cvar_t sv_cullentities_trace_prediction;
cvar_t sv_cullentities_trace_prediction_time;
static struct { unsigned int seed; int hidden; int surprises; qbool quiet; model_t world; unsigned char leafs[1]; } sight;

// Other than game_chance, this doesn't depend on the calls before.
static unsigned int sight_chance(unsigned int number)
{
	unsigned int h = sight.seed ^ (number * 0x85ebca77u);

	h = (h ^ (h >> 15)) * 0x2c1b3c6du;
	h = (h ^ (h >> 12)) * 0x297a2d39u;
	return h ^ (h >> 15);
}

static size_t sight_leafs(model_t *model, const vec3_t org, vec_t radius, unsigned char **pvsbuffer, mempool_t *pool, qbool merge)
{
	if (!sight.quiet)
		Con_Printf("leafs from %a %a %a, %a, %i %i %i\n", org[0], org[1], org[2], radius, model == &sight.world, pool == sv_mempool, merge);
	// Not every map has them.
	*pvsbuffer = sight_chance(1) & 1 ? sight.leafs : NULL;
	return 1;
}

qbool SV_CanSeeBox(int numtraces, vec_t eyejitter, vec_t enlarge, vec_t entboxexpand, vec3_t eye, vec3_t entboxmins, vec3_t entboxmaxs)
{
	if (!sight.quiet)
		Con_Printf("traces %i, %a %a %a, from %a %a %a to %a %a %a, %a %a %a\n", numtraces, eyejitter, enlarge, entboxexpand, eye[0], eye[1], eye[2],
			entboxmins[0], entboxmins[1], entboxmins[2], entboxmaxs[0], entboxmaxs[1], entboxmaxs[2]);
	return sight_chance(2) & 1;
}

void SV_AddCameraEyes(void)
{
	int i;

	if (!sight.quiet)
		Con_Printf("cameras for %i of client %i, eyes %i, leafs %i\n", sv.writeentitiestoclient_cliententitynumber, sv.writeentitiestoclient_clientnumber, sv.writeentitiestoclient_numeyes, sv.writeentitiestoclient_pvs != NULL);
	for (i = 0;i < sv.writeentitiestoclient_numeyes && !sight.quiet;i++)
		Con_Printf("eye %a %a %a\n", sv.writeentitiestoclient_eyes[i][0], sv.writeentitiestoclient_eyes[i][1], sv.writeentitiestoclient_eyes[i][2]);
	for (i = sight_chance(3) & 3;i > 1;i--)
	{
		VectorSet(sv.writeentitiestoclient_eyes[sv.writeentitiestoclient_numeyes], i, 2, 3);
		sv.writeentitiestoclient_numeyes++;
	}
}

// Marks some entities. If there are surprises, it sometimes changes something else, as code of the game may.
void SV_MarkWriteEntityStateToClient(entity_state_t *s, client_t *client)
{
	unsigned int chance = sight_chance(s->number * 8 + 4);

	if (!sight.quiet)
		Con_Printf("look at %i for %i, mark %i\n", s->number, (int)(client - svs.clients), sv.sententitiesmark);
	sv.writeentitiestoclient_stats_totalentities++;
	if (sight.surprises && (chance >> 16) % sight.surprises == 0)
		switch (chance >> 4 & 3)
		{
		case 0:
			if (sv.numsendentities > 1)
				sv.numsendentities--;
			break;
		case 1:
			s->exteriormodelforclient = sv.writeentitiestoclient_cliententitynumber;
			break;
		case 2:
			s->active = ACTIVE_NOT;
			break;
		default:
			if (chance >> 6 & 1)
				walk_error("in customizeentityforclient");
			client->movesequence++;
		}
	if ((int)(chance & 15) < sight.hidden)
	{
		if (chance & 16)
			sv.writeentitiestoclient_stats_culled_pvs++;
		else
			sv.writeentitiestoclient_stats_culled_trace++;
		return;
	}
	sv.writeentitiestoclient_stats_visibleentities++;
	sv.sententities[s->number] = sv.sententitiesmark;
}

// Prepares the server after oracle_share: its entities, and how many of 16 are hidden.
void oracle_sight(unsigned int seed, const entity_state_t *states, int count, int mark, int hidden, int surprises, qbool has_world, qbool quiet)
{
	int i;

	sight.seed = seed;
	sight.hidden = hidden;
	sight.surprises = surprises;
	sight.quiet = quiet;
	sight.world.brush.FatPVS = has_world ? sight_leafs : NULL;
	sv.worldmodel = has_world || seed & 1 ? &sight.world : NULL;
	sv.writeentitiestoclient_pvs = sight.leafs;
	memcpy(sv.sendentities, states, count * sizeof(*states));
	sv.numsendentities = count;
	sv.sententitiesmark = mark;
	memset(sv.sententities, 0, SVVM_prog->max_edicts * sizeof(int));
	// The lists aren't cleared between messages. This is none of the entities.
	for (i = 0;i <= SVVM_prog->max_edicts;i++)
		sv.writeentitiestoclient_sendstates[i] = &sv.sendentities[MAX_EDICTS - 1];
}

void oracle_set_sight(int stats, int prediction, float time)
{
	sv_cullentities_stats.integer = stats;
	sv_cullentities_trace_prediction.integer = prediction;
	sv_cullentities_trace_prediction_time.value = time;
}

// Where an entity is and sees from, and how it moves.
void oracle_place_entity(int number, const float *origin, const float *velocity, const float *offset)
{
	prvm_prog_t *prog = SVVM_prog;
	prvm_edict_t *edict = prog->edicts + number;

	VectorCopy(origin, PRVM_serveredictvector(edict, origin));
	VectorCopy(velocity, PRVM_serveredictvector(edict, velocity));
	VectorCopy(offset, PRVM_serveredictvector(edict, view_ofs));
}

// Describes what the server has chosen, and copies its entities.
void oracle_seen(const sizebuf_t *message, entity_state_t *states)
{
	int i;

	Con_Printf("message %i, client %i, viewer %i, culled %i %i, seen %i of %i, eyes %i, leafs %i, entities %i, mark %i\n",
		sv.writeentitiestoclient_msg == message, sv.writeentitiestoclient_clientnumber, sv.writeentitiestoclient_cliententitynumber,
		sv.writeentitiestoclient_stats_culled_pvs, sv.writeentitiestoclient_stats_culled_trace, sv.writeentitiestoclient_stats_visibleentities,
		sv.writeentitiestoclient_stats_totalentities, sv.writeentitiestoclient_numeyes, sv.writeentitiestoclient_pvs != NULL,
		sv.numsendentities, sv.sententitiesmark);
	for (i = 0;i < SVVM_prog->max_edicts;i++)
		Con_Printf("%i ", (int)(sv.writeentitiestoclient_sendstates[i] - sv.sendentities));
	memcpy(states, sv.sendentities, SVVM_prog->max_edicts * sizeof(*states));
}

size_t oracle_sight_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(client_t), offsetof(client_t, movesequence), offsetof(client_t, ping), offsetof(client_t, name),
		offsetof(client_t, clientcamera), offsetof(client_t, entitydatabase), offsetof(client_t, entitydatabase4),
		offsetof(client_t, entitydatabase5), offsetof(client_t, num_skippedentityframes), offsetof(client_t, lastmovesequence),
		offsetof(server_static_t, clients), offsetof(entityframe_database_t, latestframenum), offsetof(entityframe_database_t, ackframenum),
		offsetof(entityframe_database_t, frames), offsetof(entityframe_database_t, entitydata), offsetof(entityframe_database_t, deltaframe),
		offsetof(entityframe5_database_t, latestframenum), MAX_CLIENTNETWORKEYES >= 2, ACTIVE_NETWORK, ACTIVE_SHARED, MAX_EDICTS,
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For cl_ents_nq.c: a client with entities.

sizebuf_t cl_message;
static struct { unsigned int hash; unsigned int calls; int expanded; } view_log;

// Prepares the client. `states` has the baseline and the current state of each entity.
void oracle_view(int count, int space, protocolversion_t protocol, double time, const entity_state_t (*states)[2], const unsigned char *known, const unsigned char *active)
{
	int i;

	memset(&view_log, 0, sizeof(view_log));
	free(cl.entities);
	free(cl.entities_active);
	cl.entities = calloc(space, sizeof(entity_t));
	cl.entities_active = calloc(MAX_EDICTS, 1);
	memset(cl.isquakeentity, 0, sizeof(cl.isquakeentity));
	cl.max_entities = space;
	cl.num_entities = count;
	cl.lastquakeentity = 0;
	cl.mtime[0] = time;
	cls.protocol = protocol;
	for (i = 0;i < count;i++)
	{
		cl.entities[i].state_baseline = states[i][0];
		cl.entities[i].state_current = states[i][1];
		cl.entities[i].render.alpha = i;
		cl.entities_active[i] = active[i];
		cl.isquakeentity[i] = known[i];
		if (known[i])
			cl.lastquakeentity = i;
	}
}

void oracle_view_time(double time)
{
	cl.mtime[0] = time;
}

void oracle_free_view(void)
{
	free(cl.entities);
	free(cl.entities_active);
	cl.entities = NULL;
	cl.entities_active = NULL;
	cl.max_entities = cl.num_entities = 0;
}

// Copies three states of each entity, and whether it is known and active. `numbers` gets the
// size and number of entities, the last known one, how many calls of other functions there were
// and what they got, and how often something was changed that only the renderer uses.
// Without `states`, only gets the numbers.
void oracle_viewed(entity_state_t (*states)[3], unsigned char *known, unsigned char *active, int *numbers)
{
	int i, damaged = 0;

	for (i = 0;i < cl.max_entities && states;i++)
	{
		states[i][0] = cl.entities[i].state_baseline;
		states[i][1] = cl.entities[i].state_previous;
		states[i][2] = cl.entities[i].state_current;
		damaged += cl.entities[i].render.alpha != 0 && cl.entities[i].render.alpha != i;
	}
	if (states)
	{
		memcpy(known, cl.isquakeentity, MAX_EDICTS);
		memcpy(active, cl.entities_active, MAX_EDICTS);
	}
	numbers[0] = cl.max_entities;
	numbers[1] = cl.num_entities;
	numbers[2] = cl.lastquakeentity;
	numbers[3] = view_log.calls;
	numbers[4] = view_log.hash;
	numbers[5] = view_log.expanded;
	numbers[6] = damaged;
}

// As in cl_main.c, but the memory comes from the C library.
void CL_ExpandEntities(int num)
{
	int i, old = cl.max_entities;
	entity_t *entities;

	if (num < old || num >= MAX_EDICTS)
		abort();
	cl.max_entities = (num & ~255) + 256;
	entities = calloc(cl.max_entities, sizeof(entity_t));
	memcpy(entities, cl.entities, old * sizeof(entity_t));
	memset(cl.entities, 0xaa, old * sizeof(entity_t));
	free(cl.entities);
	cl.entities = entities;
	for (i = old;i < cl.max_entities;i++)
		entities[i].state_baseline = entities[i].state_previous = entities[i].state_current = defaultstate;
	view_log.expanded++;
}

void CL_MoveLerpEntityStates(entity_t *ent)
{
	view_log.calls++;
	view_log.hash = view_log.hash * 31 + (unsigned int)(ent - cl.entities) * 65536 + ent->state_current.modelindex + ent->state_previous.frame;
}

// For sv_ents5.c: models with animations and bones.

mempool_t *sv_mempool = (mempool_t *)&pools[1];
static model_t animated_models[4];
static animscene_t animated_scenes[4];

// Model 0 has nothing, model 1 has animations, the others have as many bones as they are told.
void oracle_animated_models(int bones, int more_bones, double time)
{
	static const animscene_t scenes[4] = {{"", 0, 10, 1, 20}, {"", 10, 1, 0, 0}, {"", 11, 33, 1, 0.5f}, {"", 44, 7, 1, 30}};

	memcpy(animated_scenes, scenes, sizeof(scenes));
	animated_models[1].animscenes = animated_scenes;
	animated_models[1].numframes = 4;
	animated_models[2] = animated_models[1];
	animated_models[2].num_bones = bones;
	animated_models[3].num_bones = more_bones;
	sv.time = time;
}

model_t *SV_GetModelByIndex(int modelindex)
{
	return modelindex % 5 ? &animated_models[modelindex % 5 - 1] : NULL;
}

// Says which skeleton an entity has.
void oracle_set_skeleton(int number, const skeleton_t *skeleton)
{
	SVVM_prog->edicts[number].priv.server->skeleton = *skeleton;
}

void oracle_players(int maxclients)
{
	svs.maxclients = maxclients;
}

// For cl_ents5.c: the skeletons of the client.

// Sets the time, and whether every number except 0 has a model.
void oracle_view_skeletons(double time, qbool always)
{
	int i;

	cl.time = time;
	cls.levelmempool = (mempool_t *)&pools[1];
	if (cl.model_precache[1] && cl.model_precache[5] == (always ? animated_models : NULL))
		return;
	for (i = 1; i < MAX_MODELS; i++)
		cl.model_precache[i] = i % 5 ? &animated_models[i % 5 - 1] : always ? &animated_models[0] : NULL;
}

unsigned int oracle_move_sequence(void)
{
	return cls.servermovesequence;
}

// Frees the skeletons. Each entry has 16 bytes, with a pointer to the bones at `place`.
void oracle_free_skeletons(size_t place)
{
	int i;

	for (i = 0;i < MAX_EDICTS && cl.engineskeletonobjects;i++)
		Mem_Free(*(void **)((char *)cl.engineskeletonobjects + i * 16 + place));
	Mem_Free(cl.engineskeletonobjects);
	cl.engineskeletonobjects = NULL;
	cls.servermovesequence = 0;
}

// For cl_ents.c: what the client remembers. The caller frees it.
entityframe_database_t *oracle_take_history(void)
{
	entityframe_database_t *d = cl.entitydatabase;

	cl.entitydatabase = NULL;
	return d;
}

entityframe_database_t *oracle_history(void)
{
	return cl.entitydatabase;
}

// The same for cl_ents4.c.
entityframe4_database_t *oracle_take_history4(void)
{
	entityframe4_database_t *d = cl.entitydatabase4;

	cl.entitydatabase4 = NULL;
	return d;
}

entityframe4_database_t *oracle_history4(void)
{
	return cl.entitydatabase4;
}

void CL_NewFrameReceived(int num)
{
	Con_Printf("frame %i\n", num);
}

size_t oracle_database5_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(entityframe5_database_t), offsetof(entityframe5_database_t, viewentnum), offsetof(entityframe5_database_t, packetlog),
		sizeof(entityframe5_packetlog_t), offsetof(entityframe5_packetlog_t, states), offsetof(entityframe5_packetlog_t, statsdeltabits),
		offsetof(entityframe5_database_t, maxedicts), offsetof(entityframe5_database_t, deltabits),
		offsetof(entityframe5_database_t, priorities), offsetof(entityframe5_database_t, updateframenum),
		offsetof(entityframe5_database_t, states), offsetof(entityframe5_database_t, visiblebits),
		offsetof(entityframe5_database_t, prioritychaincounts), offsetof(server_t, time), offsetof(server_static_t, maxclients),
		offsetof(model_t, numframes), offsetof(model_t, animscenes), offsetof(model_t, num_bones), sizeof(animscene_t),
		offsetof(animscene_t, framecount), offsetof(animscene_t, framerate),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For cl_ents_qw.c: what the client keeps for QuakeWorld.

cvar_t cl_rollangle;
cvar_t cl_rollspeed;

typedef struct quakeworldclient_s
{
	int maxclients, playerentity, modelindex_player;
	unsigned int incoming_sequence, outgoing_sequence, validsequence, deltasequence[QW_UPDATE_BACKUP];
	int stats[MAX_CL_STATS];
	vec3_t viewangles, mpunchangle[2], mpunchvector[2], mvelocity[2];
	vec_t mviewzoom[2];
	float idealpitch, roll[2];
}
quakeworldclient_t;

void oracle_set_quakeworld(const quakeworldclient_t *client)
{
	cl.maxclients = client->maxclients;
	cl.playerentity = client->playerentity;
	cl.qw_modelindex_player = client->modelindex_player;
	cls.qw_incoming_sequence = client->incoming_sequence;
	cls.qw_outgoing_sequence = client->outgoing_sequence;
	cl.qw_validsequence = client->validsequence;
	memcpy(cl.qw_deltasequence, client->deltasequence, sizeof(cl.qw_deltasequence));
	memcpy(cl.stats, client->stats, sizeof(cl.stats));
	memcpy(cl.viewangles, client->viewangles, sizeof(cl.viewangles));
	memcpy(cl.mpunchangle, client->mpunchangle, sizeof(cl.mpunchangle));
	memcpy(cl.mpunchvector, client->mpunchvector, sizeof(cl.mpunchvector));
	memcpy(cl.mvelocity, client->mvelocity, sizeof(cl.mvelocity));
	memcpy(cl.mviewzoom, client->mviewzoom, sizeof(cl.mviewzoom));
	cl.idealpitch = client->idealpitch;
	cl_rollangle.value = client->roll[0];
	cl_rollspeed.value = client->roll[1];
}

void oracle_quakeworld(quakeworldclient_t *client)
{
	client->maxclients = cl.maxclients;
	client->playerentity = cl.playerentity;
	client->modelindex_player = cl.qw_modelindex_player;
	client->incoming_sequence = cls.qw_incoming_sequence;
	client->outgoing_sequence = cls.qw_outgoing_sequence;
	client->validsequence = cl.qw_validsequence;
	memcpy(client->deltasequence, cl.qw_deltasequence, sizeof(cl.qw_deltasequence));
	memcpy(client->stats, cl.stats, sizeof(cl.stats));
	memcpy(client->viewangles, cl.viewangles, sizeof(cl.viewangles));
	memcpy(client->mpunchangle, cl.mpunchangle, sizeof(cl.mpunchangle));
	memcpy(client->mpunchvector, cl.mpunchvector, sizeof(cl.mpunchvector));
	memcpy(client->mvelocity, cl.mvelocity, sizeof(cl.mvelocity));
	memcpy(client->mviewzoom, cl.mviewzoom, sizeof(cl.mviewzoom));
	client->idealpitch = cl.idealpitch;
	client->roll[0] = cl_rollangle.value;
	client->roll[1] = cl_rollspeed.value;
}

entityframeqw_database_t *oracle_snapshots(void)
{
	return cl.entitydatabaseqw;
}

entityframeqw_database_t *oracle_take_snapshots(void)
{
	entityframeqw_database_t *d = cl.entitydatabaseqw;

	cl.entitydatabaseqw = NULL;
	return d;
}

size_t oracle_quakeworld_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(quakeworldclient_t), sizeof(entityframeqw_database_t), sizeof(entityframeqw_snapshot_t),
		offsetof(entityframeqw_snapshot_t, invalid), offsetof(entityframeqw_snapshot_t, num_entities),
		offsetof(entityframeqw_snapshot_t, entities),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For com_game.c: the original, the same in a build with FORCEGAME, and the replacement.

int fs_numgamedirs;
char fs_gamedirs[MAX_GAMEDIRS][MAX_QPATH];

typedef struct gamevariables_s
{
	const gamemode_t *mode, *startup, *group;
	const char **name, **network, **dir1, **dir2, **screenshot, **user;
	char *mod;
}
gamevariables_t;

#define DECLARE_GAME(id, prefix) \
	extern gamemode_t id##_mode __asm__(prefix "gamemode"), id##_startup __asm__(prefix "com_startupgamemode"), id##_group __asm__(prefix "com_startupgamegroup"); \
	extern const char *id##_name __asm__(prefix "gamename"), *id##_network __asm__(prefix "gamenetworkfiltername"), *id##_dir1 __asm__(prefix "gamedirname1"), \
		*id##_dir2 __asm__(prefix "gamedirname2"), *id##_screenshot __asm__(prefix "gamescreenshotname"), *id##_user __asm__(prefix "gameuserdirname"); \
	extern char id##_mod[MAX_OSPATH] __asm__(prefix "com_modname");
#define GAME(id) {&id##_mode, &id##_startup, &id##_group, &id##_name, &id##_network, &id##_dir1, &id##_dir2, &id##_screenshot, &id##_user, id##_mod}

DECLARE_GAME(original, "c_")
DECLARE_GAME(forced, "forced_")
DECLARE_GAME(replaced, "")
static const gamevariables_t game_versions[] = {GAME(original), GAME(forced), GAME(replaced)};
static struct { const gamevariables_t *game; addgamedirs_t result; qbool quiet; } directories = {game_versions};

// Which version runs next, and what comes out when it changes the directories.
void oracle_game_version(int version, int result, qbool quiet)
{
	directories.game = &game_versions[version];
	directories.result = (addgamedirs_t)result;
	directories.quiet = quiet;
}

static void print_name(const char *what, const char *name)
{
	Con_Printf(name ? "%s '%s', " : "%s nothing, ", what, name);
}

// Prints the variables of the version.
void oracle_print_game(void)
{
	const gamevariables_t *game = directories.game;
	int i, used = 0;

	Con_Printf("game %i, started %i of %i, ", *game->mode, *game->startup, *game->group);
	print_name("name", *game->name);
	print_name("network", *game->network);
	print_name("directory", *game->dir1);
	print_name("mod", *game->dir2);
	print_name("screenshot", *game->screenshot);
	print_name("user", *game->user);
	for (i = 0;i < MAX_OSPATH;i++)
		used += game->mod[i] != 0;
	Con_Printf("%i used\n", used);
}

// Without the checks of the original: the directories of the game and all others.
addgamedirs_t FS_SetGameDirs(int numgamedirs, const char *gamedirs[], qbool failmissing, qbool abortonfail)
{
	int i;

	if (directories.quiet)
		return directories.result;
	oracle_print_game();
	Con_Printf("%i directories, missing %i, abort %i:", numgamedirs, failmissing, abortonfail);
	for (i = 0;i < numgamedirs;i++)
		Con_Printf(" %s", gamedirs[i]);
	Con_Printf("\n");
	fs_numgamedirs = 0;
	dp_strlcpy(fs_gamedirs[fs_numgamedirs++], *directories.game->dir1, MAX_QPATH);
	if (*directories.game->dir2)
		dp_strlcpy(fs_gamedirs[fs_numgamedirs++], *directories.game->dir2, MAX_QPATH);
	for (i = 0;i < numgamedirs && fs_numgamedirs < MAX_GAMEDIRS;i++)
		dp_strlcpy(fs_gamedirs[fs_numgamedirs++], gamedirs[i], MAX_QPATH);
	return directories.result;
}

void Host_UpdateVersion(void)
{
	Con_Printf("version of %s\n", *directories.game->name);
}

size_t oracle_game_layout(size_t *out)
{
	size_t layout[] = {sizeof(com_modname), sizeof(gamemode_t), GAME_COUNT, MAX_GAMEDIRS, MAX_QPATH, GAMEDIRS_SUCCESS};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For r_modules.c.

#define KNOWN_COMMANDS 24

static xcommand_t added_command;
static struct { const char *name; xcommand_t function; } known_commands[KNOWN_COMMANDS]; // the last ones

void Cmd_AddCommand(unsigned flags, const char *cmd_name, xcommand_t function, const char *description)
{
	Con_Printf("command %s for %u: %s\n", cmd_name, flags, description);
	added_command = function;
	memmove(known_commands + 1, known_commands, sizeof(known_commands) - sizeof(known_commands[0]));
	known_commands[0].name = cmd_name;
	known_commands[0].function = function;
}

// Runs the command that was added last.
void oracle_run_command(void)
{
	added_command(NULL);
}

static char asked_name[MAX_QPATH]; // for FS_FileExists

void CL_StartVideo(void)
{
	asked_name[0] = 0;
	Con_Printf("start video\n");
}

void SCR_BeginLoadingPlaque(qbool startup)
{
	Con_Printf("loading, startup %i\n", startup);
}

void R_SkinFrame_PrepareForPurge(void)
{
	Con_Printf("prepare to purge\n");
}

void R_SkinFrame_Purge(void)
{
	Con_Printf("purge\n");
}

// For snd_mem.c. WAV and Ogg files are loaded by the original files or their replacements.

static qbool modules = true;

// Whether there is a buffer for the sound, and the engine is built with support for modules.
void oracle_set_sound(qbool buffer, qbool with_modules)
{
	snd_renderbuffer = buffer ? &renderbuffer : NULL;
	modules = with_modules;
}

// Finds one of the files that a test makes up. If its contents start with an X, it is damaged.
qbool oracle_load_module(const char *filename, sfx_t *sfx)
{
	int i;

	if (!modules)
		return false;
	Con_Printf("module of %s, peak %a, flags %u, loaded %i: ", sfx->name, sfx->volume_peak, sfx->flags, sfx->fetcher != NULL);
	i = find_file(filename, false);
	if (i < 0 || files[i].data[0] == 'X')
		return false;
	sfx->volume_peak = 0.5;
	sfx->fetcher_data = files;
	return true;
}

void SCR_PushLoadingScreen(const char *msg, float len_in_parent)
{
	Con_Printf("loading %s, %a {\n", msg, len_in_parent);
}

void SCR_PopLoadingScreen(qbool redraw)
{
	Con_Printf("} redraw %i\n", redraw);
}

// For model_sprite.c.

model_t *loadmodel;
cvar_t gl_texturecompression;
cvar_t gl_texturecompression_sprites;
static skinframe_t skinframes[4]; // missing, made out of an image, and two that replace something
static unsigned int replaced_images; // how many of 8
static skinframe_t sky_images[8]; // for r_sky.c: the sides, and two layers of clouds

void replaced_sprite_draw(entity_render_t *ent) __asm__("R_Model_Sprite_Draw"); // of the replacement

static unsigned int hash_bytes(const void *data, size_t size)
{
	const unsigned char *bytes = data;
	unsigned int hash = 2166136261u;
	size_t i;

	for (i = 0;i < size;i++)
		hash = (hash ^ bytes[i]) * 16777619u;
	return hash;
}

skinframe_t *R_SkinFrame_LoadExternal(const char *name, int textureflags, qbool complain, qbool fallbacknotexture)
{
	unsigned int hash = hash_bytes(name, strlen(name));

	Con_Printf("external %s, %x %i %i\n", name, textureflags, complain, fallbacknotexture);
	hash ^= hash >> 15;
	return (hash & 7) < replaced_images ? &skinframes[2 + (hash >> 3 & 1)] : NULL;
}

skinframe_t *R_SkinFrame_LoadInternalBGRA(const char *name, int textureflags, const unsigned char *skindata, int width, int height, int comparewidth, int compareheight, int comparecrc, qbool sRGB)
{
	int i;

	Con_Printf("internal %s, %x, %i x %i, %i %i %i %i: %x\n", name, textureflags, width, height, comparewidth, compareheight, comparecrc, sRGB, hash_bytes(skindata, (size_t)width * height * 4));
	skinframes[1].hasalpha = false;
	for (i = 0;i < width * height;i++)
		skinframes[1].hasalpha |= skindata[i * 4 + 3] < 255;
	if (!strncmp(name, "skyboxside", 10))
		return &sky_images[name[10] - '0'];
	return &skinframes[1];
}

skinframe_t *R_SkinFrame_LoadMissing(void)
{
	Con_Printf("missing\n");
	return &skinframes[0];
}

// Settings, whether there is no client, and how many images are replaced.
void oracle_set_sprites(int compression, int sprite_compression, qbool dedicated, unsigned int replaced)
{
	gl_texturecompression.integer = compression;
	gl_texturecompression_sprites.integer = sprite_compression;
	cls.state = dedicated ? ca_dedicated : ca_disconnected;
	replaced_images = replaced;
	skinframes[3].hasalpha = true;
}

// Loads a sprite into a cleared model. Returns whether that ended with an error.
qbool oracle_load_sprite(void (*load)(model_t *, void *, void *), model_t *mod, const char *name, void *buffer, void *bufferend)
{
	memset(mod, 0, sizeof(*mod));
	dp_strlcpy(mod->name, name, sizeof(mod->name));
	mod->mempool = (mempool_t *)&pools[1];
	mod->DrawDepth = R_Model_Sprite_Draw;
	mod->DrawLight = (void *)R_Model_Sprite_Draw;
	mod->radius = 16;
	loadmodel = mod;
	show_truncated = true;
	if (setjmp(abortframe))
	{
		show_truncated = false;
		return true;
	}
	load(mod, buffer, bufferend);
	show_truncated = false;
	return false;
}

// Prints everything about a sprite without the addresses of its parts, and frees it.
void oracle_describe_sprite(model_t *mod)
{
	int i, j;

	if (mod->modeldatatypestring)
		Con_Printf("%s, type %i, %i frames, sync %i, sprite type %i, %i textures, radius %a, animated %i\n", mod->modeldatatypestring, mod->type, mod->numframes, mod->synctype, mod->sprite.sprnum_type, mod->num_textures, mod->radius, mod->surfmesh.isanimated);
	for (i = 0;i < mod->numframes && mod->animscenes;i++)
	{
		const animscene_t *scene = mod->animscenes + i;
		Con_Printf("scene %.32s: %i %i %i %a\n", scene->name, scene->firstframe, scene->framecount, scene->loop, scene->framerate);
	}
	for (i = 0;i < mod->num_textures;i++)
	{
		mspriteframe_t *frame = mod->sprite.sprdata_frames + i;
		texture_t *texture = mod->data_textures + i;
		Con_Printf("frame %a %a %a %a, flags %x, contents %x, ", frame->up, frame->down, frame->left, frame->right, texture->basematerialflags, texture->supercontents);
		for (j = 0;j < Q3SHADER_MAXLAYERS;j++)
			if (texture->shaderpasses[j])
			{
				Con_Printf("pass %i with image %i%s, ", j, (int)(texture->shaderpasses[j]->skinframes[0] - skinframes), texture->shaderpasses[j] == texture->materialshaderpass ? " for the material" : "");
				Mem_Free(texture->shaderpasses[j]);
				texture->shaderpasses[j] = NULL;
			}
		texture->materialshaderpass = NULL;
		Con_Printf("rest %x\n", hash_bytes(texture, sizeof(*texture)));
	}
	if (mod->Draw == R_Model_Sprite_Draw || mod->Draw == replaced_sprite_draw)
	{
		Con_Printf("draws sprites\n");
		mod->Draw = NULL;
	}
	Mem_Free(mod->animscenes);
	Mem_Free(mod->sprite.sprdata_frames);
	Mem_Free(mod->data_textures);
	mod->animscenes = NULL;
	mod->sprite.sprdata_frames = NULL;
	mod->data_textures = NULL;
	mod->modeldatatypestring = NULL;
	Con_Printf("rest %x\n", hash_bytes(mod, sizeof(*mod)));
}

size_t oracle_sprite_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(texture_t), offsetof(texture_t, basematerialflags), offsetof(texture_t, currentmaterialflags),
		offsetof(texture_t, basealpha), offsetof(texture_t, currentskinframe), offsetof(texture_t, shaderpasses),
		offsetof(texture_t, materialshaderpass), offsetof(texture_t, surfaceflags), offsetof(texture_t, supercontents),
		offsetof(texture_t, offsetmapping), offsetof(texture_t, offsetscale), offsetof(texture_t, offsetbias),
		offsetof(texture_t, transparentsort), offsetof(texture_t, specularscalemod), offsetof(texture_t, specularpowermod),
		offsetof(texture_t, render_modellight_ambient), offsetof(texture_t, render_modellight_diffuse),
		offsetof(texture_t, render_modellight_specular),
		offsetof(skinframe_t, hasalpha), sizeof(mspriteframe_t), offsetof(mspriteframe_t, up), offsetof(mspriteframe_t, down),
		offsetof(mspriteframe_t, left), offsetof(mspriteframe_t, right), sizeof(animscene_t), offsetof(animscene_t, name),
		offsetof(animscene_t, firstframe), offsetof(animscene_t, framecount), offsetof(animscene_t, loop), offsetof(animscene_t, framerate),
		offsetof(model_t, name), offsetof(model_t, type), offsetof(model_t, mempool), offsetof(model_t, numframes),
		offsetof(model_t, synctype), offsetof(model_t, normalmins), offsetof(model_t, yawmins), offsetof(model_t, rotatedmaxs),
		offsetof(model_t, radius), offsetof(model_t, radius2), offsetof(model_t, animscenes), offsetof(model_t, num_textures),
		offsetof(model_t, num_texturesperskin), offsetof(model_t, data_textures), offsetof(model_t, surfmesh.isanimated),
		offsetof(model_t, modeldatatypestring), offsetof(model_t, Draw), offsetof(model_t, DrawDepth), offsetof(model_t, DrawLight),
		offsetof(model_t, sprite.sprnum_type), offsetof(model_t, sprite.sprdata_frames),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For r_lightning.c: a renderer that prints what it is told to do.

mempool_t *r_main_mempool = (mempool_t *)&pools[1];
entity_t cl_meshentities[NUM_MESHENTITIES];
static struct { qbool found; vec3_t start, end; } lightning;
static struct { model_t model; } scene;

static void print_floats(const char *what, const float *values, int count)
{
	int i;

	Con_Printf("%s", what);
	for (i = 0;i < count;i++)
	{
		// Which NaN an operation returns isn't defined.
		if (values[i] != values[i])
			Con_Printf(" nan");
		else
			Con_Printf(" %a", values[i]);
	}
	Con_Printf("\n");
}

void oracle_change_value(cvar_t *variable, float value)
{
	variable->integer = (int)value;
	variable->value = value;
}

// The time and place that a scene is seen from, the next beam, and whether there is a
// file with a texture for it.
void oracle_set_lightning(double time, const float *viewer, const float *start, const float *end, qbool found)
{
	r_refdef.scene.time = time;
	VectorCopy(viewer, r_refdef.view.origin);
	VectorCopy(start, lightning.start);
	VectorCopy(end, lightning.end);
	lightning.found = found;
	clear_temporary = true; // the dark parts of the texture
	cl_meshentities[MESH_SCENE].render.model = &scene.model;
	resizes = true;
	scene.model.num_surfaces = scene.model.surfmesh.num_vertices = scene.model.surfmesh.num_triangles = 0;
	if (scene.model.surfmesh.data_vertexhash)
		memset(scene.model.surfmesh.data_vertexhash, -1, scene.model.surfmesh.num_vertexhashsize * sizeof(int));
}

static void print_texture(const char *what, const texture_t *texture)
{
	int skin = texture->currentskinframe ? (int)(texture->currentskinframe - skinframes) : -1;

	Con_Printf("%s \"%s\" with image %i\n", what, texture->name, skin);
}

static void set_texture(texture_t *texture, const char *name, skinframe_t *skin)
{
	print_texture("instead of", texture);
	dp_strlcpy(texture->name, name, sizeof(texture->name));
	texture->currentskinframe = skin;
}

// For the loader of Quake 3 maps, see below.
static struct
{
	qbool used, black;
	int picture_size;
	const char *other_picture;
	model_t *parts;
	int part_count;
	struct { int width, height; } textures[4096];
	int texture_count;
} map;

qbool Mod_LoadTextureFromQ3Shader(mempool_t *mempool, const char *modelname, texture_t *texture, const char *name, qbool warnmissing, qbool fallback, int defaulttexflags, int defaultmaterialflags)
{
	Con_Printf("material %s for %s, %i %i, %x %x, pool %i\n", name, modelname, warnmissing, fallback, defaulttexflags, defaultmaterialflags, mempool == r_main_mempool);
	set_texture(texture, name, &skinframes[lightning.found ? 2 : 0]);
	texture->basematerialflags = defaultmaterialflags;
	if (map.used)
	{
		// The loader for maps doesn't keep these.
		texture->surfaceflags ^= 0x40000000;
		texture->supercontents ^= SUPERCONTENTS_SOLID;
	}
	return lightning.found;
}

void Mod_LoadCustomMaterial(mempool_t *mempool, texture_t *texture, const char *name, int supercontents, int materialflags, skinframe_t *skinframe)
{
	Con_Printf("custom material %s, %x %x, pool %i\n", name, supercontents, materialflags, mempool == r_main_mempool);
	set_texture(texture, name, skinframe);
}

void R_SkinFrame_MarkUsed(skinframe_t *skinframe)
{
	Con_Printf("keep image %i\n", (int)(skinframe - skinframes));
}

void CL_Beam_CalculatePositions(const beam_t *b, vec3_t start, vec3_t end)
{
	Con_Printf("beam of %i\n", b->entity);
	VectorCopy(lightning.start, start);
	VectorCopy(lightning.end, end);
}

// The C version of a beam uses these, and the Rust version those from Rust.
texture_t *c_Mod_Mesh_GetTexture(model_t *mod, const char *name, int defaultdrawflags, int defaulttexflags, int defaultmaterialflags);
msurface_t *c_Mod_Mesh_AddSurface(model_t *mod, texture_t *tex, qbool batchwithprevioussurface);
int c_Mod_Mesh_IndexForVertex(model_t *mod, msurface_t *surf, float x, float y, float z, float nx, float ny, float nz, float s, float t, float u, float v, float r, float g, float b, float a);
void c_Mod_Mesh_AddTriangle(model_t *mod, msurface_t *surf, int e0, int e1, int e2);

msurface_t *Mod_Mesh_AddSurface(model_t *mod, texture_t *tex, qbool batchwithprevioussurface)
{
	return c_Mod_Mesh_AddSurface(mod, tex, batchwithprevioussurface);
}

int Mod_Mesh_IndexForVertex(model_t *mod, msurface_t *surf, float x, float y, float z, float nx, float ny, float nz, float s, float t, float u, float v, float r, float g, float b, float a)
{
	return c_Mod_Mesh_IndexForVertex(mod, surf, x, y, z, nx, ny, nz, s, t, u, v, r, g, b, a);
}

void Mod_Mesh_AddTriangle(model_t *mod, msurface_t *surf, int e0, int e1, int e2)
{
	c_Mod_Mesh_AddTriangle(mod, surf, e0, e1, e2);
}

// Prints the polygons of the beams since the scene was set.
void oracle_print_beams(void)
{
	const surfmesh_t *mesh = &scene.model.surfmesh;
	int i;

	for (i = 0;i < scene.model.num_surfaces;i++)
	{
		const msurface_t *surface = scene.model.data_surfaces + i;
		print_texture("surface", surface->texture);
		Con_Printf("%i vertices, %i triangles\n", surface->num_vertices, surface->num_triangles);
	}
	for (i = 0;i < mesh->num_vertices;i++)
	{
		print_floats("position", mesh->data_vertex3f + i * 3, 3);
		print_floats("normal", mesh->data_normal3f + i * 3, 3);
		print_floats("texture", mesh->data_texcoordtexture2f + i * 2, 2);
		print_floats("light", mesh->data_texcoordlightmap2f + i * 2, 2);
		print_floats("color", mesh->data_lightmapcolor4f + i * 4, 4);
	}
	for (i = 0;i < mesh->num_triangles;i++)
		Con_Printf("triangle %i %i %i\n", mesh->data_element3i[i * 3], mesh->data_element3i[i * 3 + 1], mesh->data_element3i[i * 3 + 2]);
}

// For r_explosion.c: a world of a few walls, and a renderer that prints what it draws.

cvar_t cl_explosions_alpha_start;
cvar_t cl_explosions_alpha_end;
cvar_t cl_explosions_size_start;
cvar_t cl_explosions_size_end;
cvar_t cl_explosions_lifetime;
static struct { plane_t walls[4]; int count; int patience; } blast;
static struct { unsigned int hash; int count; } blast_traces; // since the last time they were printed
static char texture_pool, explosion_texture;

static rtexture_t *map_texture(int width, int height);

// The explosions to come: lifetime, alpha and size at the start and end.
void oracle_set_explosions(const float *values)
{
	oracle_change_value(&cl_explosions_lifetime, values[0]);
	oracle_change_value(&cl_explosions_alpha_start, values[1]);
	oracle_change_value(&cl_explosions_alpha_end, values[2]);
	oracle_change_value(&cl_explosions_size_start, values[3]);
	oracle_change_value(&cl_explosions_size_end, values[4]);
}

// The walls, as normals and distances, and after how many traces the frame is abandoned,
// or 0 for never.
void oracle_set_walls(const float (*walls)[4], int count, int patience, float extend)
{
	int i;

	for (i = 0;i < count;i++)
	{
		VectorCopy(walls[i], blast.walls[i].normal);
		blast.walls[i].dist = walls[i][3];
	}
	blast.count = count;
	blast.patience = patience;
	cl.worldmodel = &blast_world;
	difftest.state = true;
	things_everywhere(true);
	collision_extendmovelength.value = replaced_extendmovelength.value = extend;
}

// What the renderer draws with: the time of the client, factor and offset for polygons,
// brightness, and the side of triangles to leave out.
void oracle_set_renderer(double time, float factor, float offset, float brightness, int back)
{
	cl.time = time;
	r_refdef.polygonfactor = factor;
	r_refdef.polygonoffset = offset;
	r_refdef.view.colorscale = brightness;
	r_refdef.view.cullface_back = back;
}

static unsigned int hash_floats(unsigned int hash, const float *values, int count)
{
	int i;

	for (i = 0;i < count;i++)
	{
		float value = values[i] != values[i] ? NAN : values[i]; // see print_floats
		hash = (hash * 31) ^ hash_bytes(&value, sizeof(value));
	}
	return hash;
}

void oracle_print_traces(void)
{
	if (blast_traces.count)
		Con_Printf("%i traces: %x\n", blast_traces.count, blast_traces.hash);
	blast_traces.count = blast_traces.hash = 0;
}

static void touch_door(void)
{
	if (cl.worldmodel == &blast_world)
		blast_traces.hash = blast_traces.hash * 31 + 1;
	else
		Con_Printf("door\n");
}

// What a trace asked for that its world doesn't get.
static void blast_options(int type, qbool ignored, float extend, int startsupercontents)
{
	int options[] = {type, ignored, startsupercontents, cl.world.areagrid_stats_calls - searches};

	blast_traces.hash = hash_floats(blast_traces.hash, &extend, 1);
	blast_traces.hash = (blast_traces.hash * 31) ^ hash_bytes(options, sizeof(options));
	searches = cl.world.areagrid_stats_calls;
}

static void blast_trace(trace_t *trace, const vec3_t start, const vec3_t end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask, qbool surfaces)
{
	int i, options[] = {hitsupercontentsmask, skipsupercontentsmask, skipmaterialflagsmask, surfaces};
	double from, to;

	blast_traces.count++;
	blast_traces.hash = hash_floats(blast_traces.hash, start, 3);
	blast_traces.hash = hash_floats(blast_traces.hash, end, 3);
	blast_traces.hash = (blast_traces.hash * 31) ^ hash_bytes(options, sizeof(options));
	if (blast.patience && !--blast.patience)
		Host_Error("abandoned");
	for (i = 0;i < blast.count;i++)
	{
		const plane_t *wall = blast.walls + i;
		from = DotProduct(start, wall->normal) - wall->dist;
		to = DotProduct(end, wall->normal) - wall->dist;
		if (from >= 0 && to < 0 && from / (from - to) < trace->fraction)
		{
			trace->fraction = from / (from - to);
			trace->plane = *wall;
		}
	}
}

static void blast_trace_line(model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, struct trace_s *trace, const vec3_t start, const vec3_t end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	blast_trace(trace, start, end, hitsupercontentsmask, skipsupercontentsmask, skipmaterialflagsmask, false);
}

static void blast_trace_surfaces(model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, struct trace_s *trace, const vec3_t start, const vec3_t end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	blast_trace(trace, start, end, hitsupercontentsmask, skipsupercontentsmask, skipmaterialflagsmask, true);
}

static void blast_trace_point(model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, struct trace_s *trace, const vec3_t start, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	blast_trace(trace, start, start, hitsupercontentsmask, skipsupercontentsmask, skipmaterialflagsmask, false);
}

static model_t blast_world = {.TraceLine = blast_trace_line, .TraceLineAgainstSurfaces = blast_trace_surfaces, .TracePoint = blast_trace_point};

rtexturepool_t *R_AllocTexturePool(void)
{
	Con_Printf("texture pool\n");
	return (rtexturepool_t *)&texture_pool;
}

void R_FreeTexturePool(rtexturepool_t **rtexturepool)
{
	Con_Printf("free texture pool %i\n", *rtexturepool == (rtexturepool_t *)&texture_pool);
	*rtexturepool = NULL;
}

rtexture_t *R_LoadTexture2D(rtexturepool_t *rtexturepool, const char *identifier, int width, int height, const unsigned char *data, textype_t textype, int flags, int miplevel, const unsigned int *palette)
{
	Con_Printf("texture %s in pool %i, %i x %i, %i %x %i %i: %x\n", identifier, rtexturepool == (rtexturepool_t *)&texture_pool, width, height, textype, flags, miplevel, palette != NULL, hash_bytes(data, (size_t)width * height * 4));
	if (map.used)
		return map_texture(width, height);
	return (rtexture_t *)&explosion_texture;
}

void GL_BlendFunc(int blendfunc1, int blendfunc2)
{
	Con_Printf("blend %x %x\n", blendfunc1, blendfunc2);
}

void GL_DepthMask(int state)
{
	Con_Printf("depth mask %i\n", state);
}

void GL_DepthTest(int state)
{
	Con_Printf("depth test %i\n", state);
}

void GL_DepthRange(float nearfrac, float farfrac)
{
	Con_Printf("depth range %a %a\n", nearfrac, farfrac);
}

void GL_PolygonOffset(float planeoffset, float depthoffset)
{
	Con_Printf("polygon offset %a %a\n", planeoffset, depthoffset);
}

void GL_CullFace(int state)
{
	Con_Printf("cull %x\n", state);
}

void GL_Color(float cr, float cg, float cb, float ca)
{
	float color[] = {cr, cg, cb, ca};

	print_floats("color", color, 4);
}

void R_EntityMatrix(const matrix4x4_t *matrix)
{
	Con_Printf("matrix %x\n", hash_bytes(matrix, sizeof(*matrix)));
}

void R_SetupShader_Generic(rtexture_t *t, qbool usegamma, qbool notrippy, qbool suppresstexalpha)
{
	Con_Printf("shader with texture %i, %i %i %i\n", t == (rtexture_t *)&explosion_texture, usegamma, notrippy, suppresstexalpha);
}

void R_Mesh_PrepareVertices_Generic_Arrays(int numvertices, const float *vertex3f, const float *color4f, const float *texcoord2f)
{
	print_floats("first corner", vertex3f, 3);
	Con_Printf("%i vertices, %x %i %x\n", numvertices, hash_floats(0, vertex3f, numvertices * 3), color4f != NULL, hash_floats(0, texcoord2f, numvertices * 2));
}

void R_Mesh_Draw(int firstvertex, int numvertices, int firsttriangle, int numtriangles, const int *element3i, const r_meshbuffer_t *element3i_indexbuffer, int element3i_bufferoffset, const unsigned short *element3s, const r_meshbuffer_t *element3s_indexbuffer, int element3s_bufferoffset)
{
	Con_Printf("draw %i %i %i %i, %i %i %i, %x %i %i\n", firstvertex, numvertices, firsttriangle, numtriangles, element3i != NULL, element3i_indexbuffer != NULL, element3i_bufferoffset, hash_bytes(element3s, numtriangles * sizeof(unsigned short[3])), element3s_indexbuffer != NULL, element3s_bufferoffset);
}

// For r_sprites.c: a renderer that prints the pictures that it draws, unless a benchmark wants
// it to be quiet.

cvar_t vid_conwidth;
cvar_t vid_conheight;
cvar_t r_showspriteedges;
r_framebufferstate_t r_fb;
rsurfacestate_t rsurface;
int polygonelement3i[(POLYGONELEMENTS_MAXPOINTS-2)*3];
unsigned short polygonelement3s[(POLYGONELEMENTS_MAXPOINTS-2)*3];

#define SPRITES 4
#define PICTURES 4

// Also in lib.rs, like the next one.
typedef struct spritescene_s
{
	vec3_t origin, forward, left, up;
	float slope[2];
	mplane_t frustum[4];
	int pixels[2], units[2];
	int reflection, edges, patience; // after how many pictures the frame is abandoned, or 0
	int quiet;
}
spritescene_t;

typedef struct spriteinfo_s
{
	int type, pictures;
	float extents[PICTURES][4];
	int materials[PICTURES];
	int shown[PICTURES]; // the material that is shown instead, because it is animated
	matrix4x4_t matrix;
	float scale, alpha, color[3];
	int flags;
	frameblend_t blends[MAX_FRAMEBLENDS];
}
spriteinfo_t;

static struct
{
	entity_render_t entities[SPRITES], world;
	model_t models[SPRITES];
	mspriteframe_t frames[SPRITES][PICTURES];
	texture_t textures[SPRITES][PICTURES];
	rtlight_t light;
	const float *vertices;
	int patience;
	qbool quiet;
}
gallery;

void oracle_set_sprite_scene(const spritescene_t *scene)
{
	r_refdef_view_t *view = &r_refdef.view;
	int i;

	VectorCopy(scene->origin, view->origin);
	VectorCopy(scene->forward, view->forward);
	VectorCopy(scene->left, view->left);
	VectorCopy(scene->up, view->up);
	Matrix4x4_FromVectors(&view->matrix, view->forward, view->left, view->up, view->origin);
	Matrix4x4_Invert_Simple(&view->inverse_matrix, &view->matrix);
	view->frustum_x = scene->slope[0];
	view->frustum_y = scene->slope[1];
	memcpy(view->frustum, scene->frustum, sizeof(scene->frustum));
	view->width = scene->pixels[0];
	view->height = scene->pixels[1];
	oracle_change_value(&vid_conwidth, scene->units[0]);
	oracle_change_value(&vid_conheight, scene->units[1]);
	oracle_change_value(&r_showspriteedges, scene->edges);
	r_fb.water.renderingscene = scene->reflection;
	gallery.patience = scene->patience;
	gallery.quiet = scene->quiet;
	rsurface.rtlight = &gallery.light;
	rsurface.entity = NULL;
	for (i = 0;i < 6;i++)
		polygonelement3i[i] = polygonelement3s[i] = i < 3 ? i : i == 3 ? 0 : i - 2;
}

entity_render_t *oracle_set_sprite(int number, const spriteinfo_t *info)
{
	entity_render_t *ent = gallery.entities + number;
	model_t *model = gallery.models + number;
	int i;

	memset(model, 0, sizeof(*model));
	model->type = mod_sprite;
	model->sprite.sprnum_type = info->type;
	model->sprite.sprdata_frames = gallery.frames[number];
	model->num_textures = model->numframes = info->pictures;
	model->data_textures = gallery.textures[number];
	for (i = 0;i < info->pictures;i++)
	{
		mspriteframe_t *frame = gallery.frames[number] + i;
		texture_t *texture = gallery.textures[number] + i;

		frame->up = info->extents[i][0];
		frame->down = info->extents[i][1];
		frame->left = info->extents[i][2];
		frame->right = info->extents[i][3];
		texture->basematerialflags = info->materials[i];
		texture->currentframe = gallery.textures[number] + info->shown[i];
	}
	memset(ent, 0, sizeof(*ent));
	ent->model = model;
	ent->matrix = info->matrix;
	ent->scale = info->scale;
	ent->alpha = info->alpha;
	VectorCopy(info->color, ent->colormod);
	ent->flags = info->flags;
	memcpy(ent->frameblend, info->blends, sizeof(info->blends));
	return ent;
}

// Whether drawing is over for the renderer.
qbool oracle_entity_forgotten(void)
{
	return !rsurface.entity;
}

// For r_sky.c.

viddef_t vid;
cvar_t gl_texturecompression_sky;
static struct { char names[4096]; unsigned int seed; } sky;

char *va(char *buf, size_t buflen, const char *format, ...)
{
	va_list args;

	va_start(args, format);
	vsnprintf(buf, buflen, format, args);
	va_end(args);
	return buf;
}

// The files with images, whose names have a line break before and after them, and a number for
// what they look like.
void oracle_set_images(const char *names, unsigned int seed)
{
	dp_strlcpy(sky.names, names, sizeof(sky.names));
	sky.seed = seed;
}

// The scene and what is drawn of it. The world has 0 to 2 layers of clouds, or -1 if there is none.
void oracle_set_sky(double time, const float *viewer, float farclip, const int *viewport, int clouds, qbool srgb, int compression)
{
	static model_t world;

	r_refdef.scene.time = time;
	VectorCopy(viewer, r_refdef.view.origin);
	r_refdef.farclip = farclip;
	r_refdef.view.viewport.x = viewport[0];
	r_refdef.view.viewport.y = viewport[1];
	r_refdef.view.viewport.width = viewport[2];
	r_refdef.view.viewport.height = viewport[3];
	world.brush.solidskyskinframe = clouds > 0 ? &sky_images[6] : NULL;
	world.brush.alphaskyskinframe = clouds > 1 ? &sky_images[7] : NULL;
	r_refdef.scene.worldmodel = clouds < 0 ? NULL : &world;
	vid.sRGB3D = srgb;
	gl_texturecompression_sky.integer = compression;
}

// Runs the command that was added last, with these words.
void oracle_run_words(int count, const char **words)
{
	static cmd_state_t cmd;

	cmd.argc = count;
	memcpy(cmd.argv, words, count * sizeof(*words));
	cmd.null_string = "";
	added_command(&cmd);
}

unsigned char *loadimagepixelsbgra(const char *filename, qbool complain, qbool allowFixtrans, qbool convertsRGB, int *miplevel)
{
	char name[1100];
	unsigned int hash = hash_bytes(filename, strlen(filename)) ^ sky.seed;
	unsigned char *data;
	int i;

	Con_Printf("image %s, %i %i %i %i\n", filename, complain, allowFixtrans, convertsRGB, miplevel != NULL);
	dpsnprintf(name, sizeof(name), "\n%s\n", filename);
	if (!strstr(sky.names, name))
		return NULL;
	image_width = 1 + (hash >> 8 & 7);
	image_height = 1 + (hash >> 12 & 7);
	if (map.used)
	{
		// All lightmaps should be squares of the same size.
		image_width = image_height = map.picture_size;
		if (map.other_picture && strstr(filename, map.other_picture))
			image_height *= 2;
	}
	data = (unsigned char *)Mem_Alloc(tempmempool, image_width * image_height * 4);
	for (i = 0;i < image_width * image_height * 4;i++)
		data[i] = hash = hash * 1664525 + 1013904223 + (hash >> 16);
	if (map.used && map.black && strstr(filename, "_0001"))
		memset(data, 0, image_width * image_height * 4);
	return data;
}

void R_SkinFrame_PurgeSkinFrame(skinframe_t *skinframe)
{
	Con_Printf("purge image %i\n", skinframe ? (int)(skinframe - sky_images) : -1);
}

void RSurf_ActiveCustomEntity(const matrix4x4_t *matrix, const matrix4x4_t *inversematrix, int entflags, double shadertime, float r, float g, float b, float a, int numvertices, const float *vertex3f, const float *texcoord2f, const float *normal3f, const float *svector3f, const float *tvector3f, const float *color4f, int numtriangles, const int *element3i, const unsigned short *element3s, qbool wantnormals, qbool wanttangents)
{
	float color[] = {r, g, b, a};

	rsurface.entity = &gallery.world;
	gallery.vertices = vertex3f;
	if (gallery.quiet)
		return;
	print_floats("matrix", matrix->m[0], 16);
	print_floats("inverse", inversematrix->m[0], 16);
	print_floats("color", color, 4);
	Con_Printf("flags %x, time %a, %i %i %i %i, %i %i\n", entflags, shadertime, normal3f != NULL, svector3f != NULL, tvector3f != NULL, color4f != NULL, wantnormals, wanttangents);
	// Sprites only have corners later.
	Con_Printf("%i corners: %x %x, %i triangles: %x %x\n", numvertices, rsurface.rtlight ? 0 : hash_bytes(vertex3f, numvertices * sizeof(vec3_t)), hash_bytes(texcoord2f, numvertices * sizeof(float[2])), numtriangles, hash_bytes(element3i, numtriangles * sizeof(int[3])), hash_bytes(element3s, numtriangles * sizeof(unsigned short[3])));
}

static int picture_number(const texture_t *texture)
{
	return (int)(texture - gallery.textures[0]);
}

texture_t *R_GetCurrentTexture(texture_t *t)
{
	int i;

	if (!gallery.quiet)
		Con_Printf("picture %i, %i\n", picture_number(t), rsurface.entity == &gallery.world);
	t = t->currentframe;
	t->currentmaterialflags = t->basematerialflags;
	for (i = 0;i < 3;i++)
	{
		t->render_modellight_ambient[i] = (picture_number(t) + 1) * 0.3f + i;
		t->render_modellight_diffuse[i] = (picture_number(t) + 1) * 0.7f - i;
		t->render_modellight_lightdir_world[i] = t->render_modellight_lightdir_local[i] = i;
		t->render_modellight_specular[i] = i * 0.1f;
		t->render_glowmod[i] = t->render_lightmap_ambient[i] = 5 + i;
	}
	return t;
}

void R_DebugLine(vec3_t start, vec3_t end)
{
	print_floats("line from", start, 3);
	print_floats("line to", end, 3);
}

void R_DrawCustomSurface_Texture(texture_t *texture, const matrix4x4_t *texmatrix, int materialflags, int firstvertex, int numvertices, int firsttriangle, int numtriangles, qbool writedepth, qbool prepass, qbool ui)
{
	int i;

	if (gallery.quiet)
		return;
	Con_Printf("draw picture %i, matrix %x, flags %x %x, %i %i %i %i, %i %i %i\n", picture_number(texture), hash_bytes(texmatrix, sizeof(*texmatrix)), materialflags, texture->currentmaterialflags, firstvertex, numvertices, firsttriangle, numtriangles, writedepth, prepass, ui);
	print_floats("lights", texture->render_glowmod, 3 * 7);
	for (i = 0;i < numvertices;i++)
		print_floats("corner", gallery.vertices + i * 3, 3);
	if (gallery.patience && !--gallery.patience)
		Host_Error("abandoned");
}

// For snd_sdl.c: an audio device that prints what it is told to do.

#include "../../bridge_sdl.c"

qbool snd_threaded;
bool snd_blocked;
cvar_t snd_bufferlength;
cvar_t snd_channellayout = {.name = "snd_channellayout"};
cvar_t developer_insane;
qbool vid_activewindow;

// Also in lib.rs.
typedef struct audiodevice_s
{
	int fails; // 0 for never, 1 to initialize, 2 to open
	int number, freq, channels, samples; // what it is, whatever is wanted
	SDL_AudioCallback callback;
}
audiodevice_t;

static audiodevice_t audiodevice;

audiodevice_t *oracle_audio_device(void)
{
	return &audiodevice;
}

// Settings: the length of a block and the order of channels, whether to be silent and to
// complain, and whether the player uses the window.
void oracle_set_audio(float length, int layout, qbool blocked, qbool insane, qbool active)
{
	snd_bufferlength.value = length;
	oracle_change_setting(&snd_channellayout, layout);
	snd_blocked = blocked;
	developer_insane.integer = insane;
	vid_activewindow = active;
}

qbool oracle_audio_is_threaded(void)
{
	return snd_threaded;
}

snd_ringbuffer_t **oracle_render_buffer(void)
{
	return &snd_renderbuffer;
}

// Asks for sound as the device does. Returns whether that ended the engine.
qbool oracle_ask_for_sound(unsigned char *stream, int len)
{
	if (setjmp(abortframe))
		return true;
	audiodevice.callback(NULL, stream, len);
	return false;
}

int SDL_InitSubSystem(Uint32 flags)
{
	Con_Printf("initialize %x\n", flags);
	return audiodevice.fails == 1 ? -1 : 0;
}

const char *SDL_GetError(void)
{
	return "no such device";
}

SDL_AudioDeviceID SDL_OpenAudioDevice(const char *device, int iscapture, const SDL_AudioSpec *desired, SDL_AudioSpec *obtained, int allowed_changes)
{
	Con_Printf("open %i %i, %i %x %i %i %i %i %u %i, changes %x\n", device != NULL, iscapture, desired->freq, desired->format, desired->channels, desired->silence, desired->samples, desired->padding, desired->size, desired->userdata != NULL, allowed_changes);
	if (audiodevice.fails == 2)
		return 0;
	*obtained = *desired;
	obtained->freq = audiodevice.freq;
	obtained->channels = audiodevice.channels;
	obtained->samples = audiodevice.samples;
	audiodevice.callback = desired->callback;
	return audiodevice.number;
}

void SDL_PauseAudioDevice(SDL_AudioDeviceID dev, int pause_on)
{
	Con_Printf("pause %u: %i, buffer %i\n", dev, pause_on, snd_renderbuffer != NULL);
}

void SDL_LockAudioDevice(SDL_AudioDeviceID dev)
{
	Con_Printf("lock %u\n", dev);
}

void SDL_UnlockAudioDevice(SDL_AudioDeviceID dev)
{
	Con_Printf("unlock %u\n", dev);
}

void SDL_CloseAudioDevice(SDL_AudioDeviceID dev)
{
	Con_Printf("close %u, buffer %i\n", dev, snd_renderbuffer != NULL);
}

void R_DrawCustomSurface(skinframe_t *skinframe, const matrix4x4_t *texmatrix, int materialflags, int firstvertex, int numvertices, int firsttriangle, int numtriangles, qbool writedepth, qbool prepass, qbool ui)
{
	Con_Printf("draw image %i, %x, %i %i, %i %i, %i %i %i\n", skinframe ? (int)(skinframe - sky_images) : -1, materialflags, firstvertex, numvertices, firsttriangle, numtriangles, writedepth, prepass, ui);
	print_floats("moved", texmatrix->m[0], 16);
}

void GL_Scissor(int x, int y, int width, int height)
{
	Con_Printf("scissor %i %i %i %i\n", x, y, width, height);
}

void GL_ScissorTest(int state)
{
	Con_Printf("scissor test %i\n", state);
}

// For r_stats.c.

host_static_t host;
cvar_t r_speeds;
int sb_lines;
qbool r_draw2d_force;
static dp_font_t font;
dp_fonts_t dp_fonts = {&font, 1};
static struct { double now; unsigned int seed; int leaf; cl_locnode_t location; mleaf_t leafs[4]; } report;
static struct { unsigned int hash; int count; } drawn_lines; // since the last time they were printed

// What the renderer has counted.
void oracle_set_statistics(const int *values)
{
	memcpy(r_refdef.stats, values, sizeof(r_refdef.stats));
}

int oracle_count_statistics(void)
{
	return r_stat_count;
}

// Forgets the ranges of the graph, which are still there after it is gone.
void oracle_forget_ranges(void)
{
	memset(cls.r_speeds_graph_datamin, 0, sizeof(cls.r_speeds_graph_datamin));
	memset(cls.r_speeds_graph_datamax, 0, sizeof(cls.r_speeds_graph_datamax));
}

// The time of the clock, and a number for how fast it runs.
void oracle_set_clock(double now, unsigned int seed)
{
	report.now = now;
	report.seed = seed;
}

// How much to show, the size of the screen, and the height of the status bar.
void oracle_set_screen(int speeds, float width, float height, int lines)
{
	oracle_change_value(&r_speeds, speeds);
	oracle_change_value(&vid_conwidth, width);
	oracle_change_value(&vid_conheight, height);
	sb_lines = lines;
}

// Prints what the engine has of the graph, and how many statistics aren't 0.
void oracle_print_graph(void)
{
	size_t size = cls.r_speeds_graph_length * sizeof(r_refdef.stats);
	int i, counted = 0;

	for (i = 0;i < r_stat_count;i++)
		counted += r_refdef.stats[i] != 0;
	Con_Printf("%i counted, forced %i, graph of %i, last %i, %x, from %x to %x\n", counted, r_draw2d_force, cls.r_speeds_graph_length, cls.r_speeds_graph_current,
		cls.r_speeds_graph_data ? hash_bytes(cls.r_speeds_graph_data, size) : 0,
		hash_bytes(cls.r_speeds_graph_datamin, sizeof(cls.r_speeds_graph_datamin)), hash_bytes(cls.r_speeds_graph_datamax, sizeof(cls.r_speeds_graph_datamax)));
}

static mleaf_t *report_leaf(model_t *model, const vec3_t p)
{
	print_floats("leaf at", p, 3);
	return report.leaf < 0 ? NULL : &report.leafs[report.leaf];
}

// The scene that was drawn. The viewer is in one of 4 leafs, or -1 for none, -2 if the world
// can't tell, and -3 without a world.
void oracle_set_scene(double realtime, double time, const float *viewer, const float *forward, float quality, float brightness, int particles, const char *location, int leaf)
{
	static model_t world;
	static msurface_t surfaces[8];
	static int visible[8] = {7, 0, 3, 3, 1, 6, 2, 5};
	int i;

	host.realtime = realtime;
	cl.time = time;
	VectorCopy(viewer, r_refdef.view.origin);
	VectorCopy(forward, r_refdef.view.forward);
	VectorCopy(viewer, cl.movement_origin);
	r_refdef.view.quality = quality;
	r_refdef.view.colorscale = brightness;
	cl.num_particles = particles;
	report.location.name = (char *)location;
	report.leaf = leaf;
	for (i = 0;i < 8;i++)
		surfaces[i].num_triangles = 1 << i;
	for (i = 0;i < 4;i++)
	{
		report.leafs[i].clusterindex = 100 + i;
		report.leafs[i].areaindex = 10 + i;
		report.leafs[i].numleafbrushes = 20 + i;
		report.leafs[i].numleafsurfaces = i * 2;
		report.leafs[i].firstleafsurface = visible + i / 2;
	}
	world.brush.data_leafs = report.leafs;
	world.brush.PointInLeaf = leaf > -2 ? report_leaf : NULL;
	world.num_surfaces = 8;
	world.data_surfaces = surfaces;
	r_refdef.scene.worldmodel = leaf > -3 ? &world : NULL;
}

cl_locnode_t *CL_Locs_FindNearest(const vec3_t point)
{
	print_floats("location of", point, 3);
	return report.location.name ? &report.location : NULL;
}

static qbool clock_changes; // see oracle_program_settings

double Sys_DirtyTime(void)
{
	Con_Printf("clock\n");
	report.seed = report.seed * 1664525 + 1013904223;
	if (clock_changes && report.seed >> 28 == 1)
		report.now += 3000; // as if it had been set by someone
	else if (clock_changes && report.seed >> 28 == 2)
		report.now -= 10;
	else if (clock_changes && report.seed >> 28 == 3)
		report.now += 1000;
	return report.now += (report.seed >> 8) * 1e-9;
}

void GL_Finish(void)
{
	Con_Printf("finish\n");
}

void DrawQ_Line(float width, float x1, float y1, float x2, float y2, float r, float g, float b, float alpha, int flags)
{
	float line[] = {width, x1, y1, x2, y2, r, g, b, alpha, flags};

	if (!drawn_lines.count++)
		print_floats("line", line, 10);
	drawn_lines.hash = hash_floats(drawn_lines.hash, line, 10);
}

void oracle_print_lines(void)
{
	if (drawn_lines.count)
		Con_Printf("%i lines: %x\n", drawn_lines.count, drawn_lines.hash);
	drawn_lines.count = drawn_lines.hash = 0;
}

void DrawQ_Fill(float x, float y, float width, float height, float red, float green, float blue, float alpha, int flags)
{
	float area[] = {x, y, width, height, red, green, blue, alpha, flags};

	oracle_print_lines();
	r_refdef.stats[r_stat_draws]++;
	Con_Printf("forced %i, ", r_draw2d_force);
	print_floats("fill", area, 9);
}

float DrawQ_String(float x, float y, const char *text, size_t maxlen, float scalex, float scaley, float basered, float basegreen, float baseblue, float basealpha, int flags, int *outcolor, qbool ignorecolorcodes, const dp_font_t *fnt)
{
	float values[] = {x, y, scalex, scaley, basered, basegreen, baseblue, basealpha, flags};

	oracle_print_lines();
	Con_Printf("forced %i, text \"%.*s\", %i %i %i %i, ", r_draw2d_force, maxlen ? (int)maxlen : (int)strlen(text), text, maxlen != 0, outcolor != NULL, ignorecolorcodes, fnt == &font);
	print_floats("at", values, 9);
	return 0;
}

// For dpvsimpledecode.c.

static _Thread_local int video_channel; // for its sound, or -2 if there is none

void oracle_set_video_channel(int channel)
{
	video_channel = channel;
}

int oracle_video_layout(int *out)
{
	const int layout[] =
	{
		sizeof(clvideo_t), offsetof(clvideo_t, state), offsetof(clvideo_t, stream), offsetof(clvideo_t, starttime),
		offsetof(clvideo_t, framenum), offsetof(clvideo_t, framerate), offsetof(clvideo_t, imagedata), offsetof(clvideo_t, cachepic),
		offsetof(clvideo_t, name), offsetof(clvideo_t, width), offsetof(clvideo_t, height), offsetof(clvideo_t, close),
		offsetof(clvideo_t, getwidth), offsetof(clvideo_t, getheight), offsetof(clvideo_t, getframerate),
		offsetof(clvideo_t, getaspectratio), offsetof(clvideo_t, decodeframe), offsetof(clvideo_t, lasttime),
		offsetof(clvideo_t, suspended), offsetof(clvideo_t, filename), sizeof(((clvideo_t *)NULL)->filename),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

sfx_t *S_PrecacheSound(const char *name, qbool complain, qbool levelsound)
{
	static sfx_t sound;

	Con_Printf("sound %s, %i %i\n", name, complain, levelsound);
	return video_channel == -2 ? NULL : &sound;
}

int S_StartSound(int entnum, int entchannel, sfx_t *sfx, vec3_t origin, float fvol, float attenuation)
{
	float values[] = {origin[0], origin[1], origin[2], fvol, attenuation};

	Con_Printf("start %i %i, ", entnum, entchannel);
	print_floats("at", values, 5);
	return video_channel;
}

// For taskqueue.c. Threads come from the test, see lib.rs.

#include "taskqueue.h"

typedef int (*threadfunction_t)(void *);

static _Thread_local const char *thread_name;
static struct { void *(*start)(threadfunction_t, void *); int (*wait)(void *); int locks; } threads;

void oracle_set_threads(void *(*start)(threadfunction_t, void *), int (*wait)(void *))
{
	threads.start = start;
	threads.wait = wait;
}

// How often the lock was taken and not given back.
int oracle_locks(void)
{
	return threads.locks;
}

size_t oracle_task_size(void)
{
	return sizeof(taskqueue_task_t);
}

// The parts of SDL for this and for thread_sdl.c. lib.rs has mutexes and condition variables.

SDL_bool SDL_AtomicTryLock(SDL_SpinLock *lock)
{
	if (__atomic_exchange_n(lock, 1, __ATOMIC_ACQUIRE))
		return SDL_FALSE;
	threads.locks++; // only the thread with the lock does this
	return SDL_TRUE;
}

void SDL_AtomicLock(SDL_SpinLock *lock)
{
	while (!SDL_AtomicTryLock(lock))
	{
#ifndef WIN32
		sched_yield(); // SDL lets other threads run, too
#endif
	}
}

void SDL_AtomicUnlock(SDL_SpinLock *lock)
{
	threads.locks--;
	__atomic_store_n(lock, 0, __ATOMIC_RELEASE);
}

int SDL_AtomicGet(SDL_atomic_t *a)
{
	return __atomic_load_n(&a->value, __ATOMIC_SEQ_CST);
}

int SDL_AtomicSet(SDL_atomic_t *a, int v)
{
	return __atomic_exchange_n(&a->value, v, __ATOMIC_SEQ_CST);
}

int SDL_AtomicAdd(SDL_atomic_t *a, int v)
{
	return __atomic_fetch_add(&a->value, v, __ATOMIC_SEQ_CST);
}

SDL_Thread *SDL_CreateThread(SDL_ThreadFunction function, const char *name, void *data)
{
	thread_name = name;
	return threads.start(function, data);
}

// The name of the last thread.
const char *oracle_thread_name(void)
{
	return thread_name;
}

void SDL_WaitThread(SDL_Thread *thread, int *status)
{
	Con_Printf("wait, or %i\n", *status);
	if (thread)
		*status = threads.wait(thread);
}

double Sys_Sleep(double time)
{
	Con_Printf("sleep %f\n", time);
	return time;
}

// The memory of a queue. This keeps what was there, and clears the rest.
static void *resize_queue(void *data, size_t size)
{
	static struct { void *data; size_t size; } queues[2]; // of C and of Rust
	int i = queues[0].data == data ? 0 : 1;

	if (queues[i].data != data)
		abort();
	allocations += !data;
	last_allocation = size;
	if (!(data = realloc(data, size)))
		abort();
	memset((char *)data + queues[i].size, 0, size - queues[i].size);
	queues[i].data = data;
	queues[i].size = size;
	return data;
}

// For sv_save.c: a small game. Its state is printed, and what is written to a file is kept.

#define SAVED_FIELDS 12 // of each entity, see saved_program
#define SAVED_GLOBALS 6
#define SAVED_MODEL(name) ((model_t *)(size_t)(hash_bytes(name, strlen(name)) | 1))

int current_skill;
cvar_t skill = {.name = "skill"};
cvar_t developer_entityparsing;
static struct { char *data; size_t size, space; } written;
static struct { prvm_vec_t globals[SAVED_GLOBALS]; cmd_state_t commands; int cvars; int local; client_t *clients; } saved;

static void saved_error(const char *format, ...)
{
	va_list args;

	va_start(args, format);
	vsnprintf(error_text, sizeof(error_text), format, args);
	va_end(args);
	longjmp(abortframe, 1);
}

static void saved_places(prvm_prog_t *prog)
{
	int i;

	for (i = 0; i < prog->max_edicts; i++)
	{
		prog->edicts[i].priv.server = (edict_engineprivate_t *)prog->edictprivate + i;
		prog->edicts[i].fields.fp = prog->edictsfields.fp + i * prog->entityfields;
	}
}

// A program with some entities, all zero.
static void saved_program(prvm_prog_t *prog, const char *name, int count)
{
	static char strings[] = "\0The Slipgate Complex\0\"a\ttab\", and a name that is too long for a comment\0caf\xc3\xa9 % s\x7f\n_";

	memset(prog, 0, sizeof(*prog));
	memset(&prog->fieldoffsets, 0xff, sizeof(prog->fieldoffsets));
	memset(&prog->globaloffsets, 0xff, sizeof(prog->globaloffsets));
	prog->name = name;
	prog->strings = strings;
	prog->stringssize = sizeof(strings);
	prog->num_edicts = prog->max_edicts = count;
	prog->limit_edicts = MAX_EDICTS;
	prog->edicts = calloc(MAX_EDICTS, sizeof(*prog->edicts));
	prog->edictprivate = calloc(count, sizeof(edict_engineprivate_t));
	prog->edictsfields.fp = calloc(count * SAVED_FIELDS, sizeof(prvm_vec_t));
	prog->entityfields = SAVED_FIELDS;
	memset(saved.globals, 0, sizeof(saved.globals));
	prog->globals.fp = saved.globals;
	prog->numglobals = SAVED_GLOBALS;
	prog->progs_mempool = (mempool_t *)&pools[1];
	prog->console_cmd = &saved.commands;
	saved.commands.cvars = (cvar_state_t *)&saved.cvars;
	prog->error_cmd = saved_error;
	prog->globaloffsets.killed_monsters = 1;
	prog->globaloffsets.total_monsters = 2;
	prog->globaloffsets.intermission_running = 3;
	prog->fieldoffsets.origin = 0;
	prog->fieldoffsets.mins = 3;
	prog->fieldoffsets.maxs = 6;
	prog->fieldoffsets.deadflag = 9;
	prog->fieldoffsets.message = 10;
	prog->fieldoffsets.solid = 11;
	Mem_ExpandableArray_NewArray(&prog->stringbuffersarray, prog->progs_mempool, sizeof(prvm_stringbuffer_t), 64);
	saved_places(prog);
}

static void saved_free(prvm_prog_t *prog)
{
	if (prog->console_cmd != &saved.commands) // not from saved_program
		return;
	BufStr_Flush(prog);
	free(prog->edicts);
	free(prog->edictprivate);
	free(prog->edictsfields.fp);
	memset(prog, 0, sizeof(*prog));
}

// Only what this uses. All of it takes much longer.
static void saved_clear_server(void)
{
	sv.active = sv.paused = sv.loadgame = false;
	sv.time = 0;
	sv.worldbasename[0] = sv.worldname[0] = 0;
	memset(&sv.world, 0, sizeof(sv.world));
	memset(sv.lightstyles, 0, sizeof(sv.lightstyles));
	memset(sv.model_precache, 0, sizeof(sv.model_precache));
	memset(sv.models, 0, sizeof(sv.models));
	memset(sv.sound_precache, 0, sizeof(sv.sound_precache));
}

static void saved_disconnect(qbool leaving, const char *reason, ...)
{
	Con_Printf("disconnect %i %s\n", leaving, reason ? reason : "(null)");
}

static void saved_menu(void)
{
	Con_Print("menu\n");
}

static void saved_connect(void)
{
	Con_Print("connect\n");
}

// Starts anew. The first program is the server's, the second one is another.
void oracle_new_game(qbool active, qbool client, int local, int players, int entities, double now)
{
	int i;

	for (i = 0;i < 2;i++)
	{
		saved_free(prvm_prog_list + i);
		saved_program(prvm_prog_list + i, i ? "menu" : "server", entities);
	}
	free(saved.clients);
	svs.clients = saved.clients = calloc(players, sizeof(client_t));
	svs.maxclients = players;
	for (i = 0;i < players;i++)
		svs.clients[i].edict = SVVM_prog->edicts + i + 1;
	saved_clear_server();
	sv.active = active;
	host.realtime = now;
	host.hook.Disconnect = client ? saved_disconnect : NULL;
	host.hook.ToggleMenu = client ? saved_menu : NULL;
	host.hook.ConnectLocal = client ? saved_connect : NULL;
	cls.demonum = 3;
	current_skill = 9;
	skill.value = 9;
	saved.local = local;
	landscape.quiet = false;
	landscape.surprises = 0;
}

prvm_prog_t *oracle_saved_program(int program)
{
	return prvm_prog_list + program;
}

// The numbers of an entity of a program, or its global variables for -1.
prvm_vec_t *oracle_saved_numbers(int program, int entity)
{
	prvm_prog_t *prog = prvm_prog_list + program;

	return entity < 0 ? prog->globals.fp : prog->edicts[entity].fields.fp;
}

void oracle_remove_entity(int program, int entity)
{
	prvm_prog_list[program].edicts[entity].free = true;
}

void oracle_set_player(int number, qbool active)
{
	svs.clients[number].active = active;
}

void oracle_set_map(const char *name, double time)
{
	dp_strlcpy(sv.worldbasename, name, sizeof(sv.worldbasename));
	sv.time = time;
}

// What was written to a file since the last call.
const char *oracle_written(size_t *length)
{
	*length = written.size;
	written.size = 0;
	return written.data;
}

// Runs a command with these words. Returns whether it left with an error.
qbool oracle_try_command(void (*command)(cmd_state_t *), int count, const char **words)
{
	static cmd_state_t cmd;

	cmd.argc = count;
	memcpy(cmd.argv, words, count * sizeof(*words));
	cmd.null_string = "";
	if (setjmp(abortframe))
		return true;
	command(&cmd);
	return false;
}

static void print_bits(const char *what, const prvm_vec_t *values, int count)
{
	int i;

	Con_Print(what);
	for (i = 0;i < count;i++)
		Con_Printf(" %08x", ((const unsigned int *)values)[i]);
	Con_Print("\n");
}

// Prints everything that loading can change.
void oracle_print_saved(void)
{
	prvm_prog_t *prog = SVVM_prog;
	unsigned int removed = 0;
	int i, k, empty = 0;

	Con_Printf("server %i %i %i \"%s\" %a\n", sv.active, sv.paused, sv.loadgame, sv.worldbasename, sv.time);
	Con_Printf("skill %i %f demo %i\n", current_skill, skill.value, cls.demonum);
	for (i = 0;i < svs.maxclients;i++)
		print_bits("player", svs.clients[i].spawn_parms, NUM_SPAWN_PARMS);
	for (i = 0;i < MAX_LIGHTSTYLES;i++)
		if (sv.lightstyles[i][0])
			Con_Printf("style %i \"%s\"\n", i, sv.lightstyles[i]);
	for (i = 0;i < MAX_MODELS;i++)
		if (sv.model_precache[i][0] || sv.models[i])
			Con_Printf("model %i \"%s\" %i\n", i, sv.model_precache[i], sv.models[i] == SAVED_MODEL(sv.model_precache[i]));
	for (i = 0;i < MAX_SOUNDS;i++)
		if (sv.sound_precache[i][0])
			Con_Printf("sound %i \"%s\"\n", i, sv.sound_precache[i]);
	Con_Printf("lists %i\n", (int)Mem_ExpandableArray_IndexRange(&prog->stringbuffersarray));
	for (i = 0;i < (int)Mem_ExpandableArray_IndexRange(&prog->stringbuffersarray);i++)
	{
		prvm_stringbuffer_t *list = Mem_ExpandableArray_RecordAtIndex(&prog->stringbuffersarray, i);

		if (!list)
			continue;
		Con_Printf("list %i flags %i, %i of %i\n", i, list->flags, list->num_strings, list->max_strings);
		for (k = 0;k < list->num_strings;k++)
			if (list->strings[k])
				Con_Printf("%i \"%s\"\n", k, list->strings[k]);
	}
	print_bits("globals", prog->globals.fp, SAVED_GLOBALS);
	Con_Printf("entities %i of %i\n", prog->num_edicts, prog->max_edicts);
	for (i = 0;i < prog->max_edicts;i++)
	{
		qbool linked = prog->edicts[i].priv.server->areagrid[0].list.prev != NULL;

		for (k = 0;k < SAVED_FIELDS && !((int *)prog->edicts[i].fields.fp)[k];k++)
			;
		if (k == SAVED_FIELDS && !linked)
		{
			empty++;
			if (prog->edicts[i].free)
				removed = removed * 31 + i;
			continue;
		}
		Con_Printf("entity %i%s%s", i, prog->edicts[i].free ? " free" : "", linked ? " linked" : "");
		print_bits("", prog->edicts[i].fields.fp, SAVED_FIELDS);
	}
	Con_Printf("%i empty, removed %08x\n", empty, removed);
}

size_t oracle_saved_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(savedserver_t), offsetof(savedserver_t, paused), offsetof(savedserver_t, loadgame), offsetof(savedserver_t, time),
		offsetof(savedserver_t, map), offsetof(savedserver_t, worldname), offsetof(savedserver_t, world),
		offsetof(savedserver_t, lightstyles), offsetof(savedserver_t, model_precache), offsetof(savedserver_t, models),
		offsetof(savedserver_t, sound_precache), offsetof(savedserver_t, spawn_parms), offsetof(savedserver_t, realtime),
		sizeof(prvm_stringbuffer_t), offsetof(prvm_stringbuffer_t, num_strings), offsetof(prvm_stringbuffer_t, strings),
		offsetof(prvm_stringbuffer_t, origin), offsetof(prvm_stringbuffer_t, flags),
		SAVEGAME_COMMENT_LENGTH, NUM_SPAWN_PARMS, MAX_QPATH, sizeof(sv.lightstyles[0]), MAX_LIGHTSTYLES, MAX_MODELS, MAX_SOUNDS,
		MAX_EDICTS, STRINGBUFFER_SAVED, STRINGBUFFER_QCFLAGS, STRINGBUFFER_TEMP, sizeof(com_token),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

qfile_t *FS_OpenRealFile(const char *filepath, const char *mode, qbool quiet)
{
	qfile_t *file;

	Con_Printf("create %s %s %i\n", filepath, mode, quiet);
	if (!strncmp(filepath, "locked", 6))
		return NULL;
	open_files++;
	file = calloc(1, sizeof(qfile_t));
	file->recorded = !strncmp(filepath, "video/", 6);
	return file;
}

// Makes room for something else to keep.
static void reserve_written(size_t size)
{
	while (written.space <= written.size + size)
		if (!(written.data = realloc(written.data, written.space = max(written.space * 2, 1 << 16))))
			abort();
}

int FS_Printf(qfile_t *file, const char *format, ...)
{
	va_list args;
	int length;

	reserve_written(0);
	for (;;)
	{
		va_start(args, format);
		length = vsnprintf(written.data + written.size, written.space - written.size, format, args);
		va_end(args);
		if (length < 0)
			abort();
		if (written.size + length < written.space)
			break;
		written.data = realloc(written.data, written.space *= 2);
	}
	written.size += length;
	return length;
}

int FS_Print(qfile_t *file, const char *msg)
{
	return FS_Printf(file, "%s", msg);
}

static void saved_write(qfile_t *f, const prvm_vec_t *values, int count)
{
	int i;

	FS_Print(f, "{\n");
	for (i = 0;i < count;i++)
		if (((const int *)values)[i])
			FS_Printf(f, "\"n%i\" \"%.9g\"\n", i, values[i]);
	FS_Print(f, "}\n");
}

void PRVM_ED_WriteGlobals(prvm_prog_t *prog, qfile_t *f)
{
	saved_write(f, prog->globals.fp, prog->numglobals);
}

void PRVM_ED_Write(prvm_prog_t *prog, qfile_t *f, prvm_edict_t *ed)
{
	saved_write(f, ed->fields.fp, ed->free ? 0 : prog->entityfields);
}

// Reads names and values until a brace. Returns how many.
static int saved_parse(prvm_prog_t *prog, const char *data, prvm_vec_t *values, int count)
{
	int i, pairs;

	for (pairs = 0;;pairs++)
	{
		if (!COM_ParseToken_Simple(&data, false, false, true))
			prog->error_cmd("no brace at the end");
		if (com_token[0] == '}')
			return pairs;
		i = com_token[0] == 'n' ? atoi(com_token + 1) : -1;
		if (!COM_ParseToken_Simple(&data, false, true, true) || com_token[0] == '}')
			prog->error_cmd("%i has no value", i);
		if (i >= 0 && i < count)
			values[i] = atof(com_token);
		else
			Con_Printf("%i is unknown\n", i);
	}
}

void PRVM_ED_ParseGlobals(prvm_prog_t *prog, const char *data)
{
	saved_parse(prog, data, prog->globals.fp, SAVED_GLOBALS);
}

const char *PRVM_ED_ParseEdict(prvm_prog_t *prog, const char *data, prvm_edict_t *ent, qbool saveload)
{
	if (!saveload)
		Con_Print("not saved\n");
	if (!saved_parse(prog, data, ent->fields.fp, SAVED_FIELDS))
		ent->free = true;
	return data;
}

void Cvar_UpdateAllAutoCvars(cvar_state_t *cvars)
{
	Con_Printf("settings %i\n", cvars == (cvar_state_t *)&saved.cvars);
}

void PRVM_MEM_IncreaseEdicts(prvm_prog_t *prog)
{
	int count = min(prog->max_edicts + 256, prog->limit_edicts);
	prvm_vec_t *fields = calloc(count * prog->entityfields, sizeof(*fields));
	edict_engineprivate_t *priv = calloc(count, sizeof(*priv));

	Con_Printf("%i entities instead of %i\n", count, prog->max_edicts);
	memcpy(fields, prog->edictsfields.fp, prog->max_edicts * prog->entityfields * sizeof(*fields));
	memcpy(priv, prog->edictprivate, prog->max_edicts * sizeof(*priv));
	free(prog->edictsfields.fp);
	free(prog->edictprivate);
	prog->edictsfields.fp = fields;
	prog->edictprivate = priv;
	prog->max_edicts = count;
	saved_places(prog);
}

int SV_IsLocalServer(void)
{
	return saved.local;
}

// The players move, as when the game has space for more of them than before.
void SV_SpawnServer(const char *map)
{
	static const vec3_t mins = {-512, -512, -64}, maxs = {512, 512, 64};
	client_t *clients;
	int i;

	Con_Printf("spawn \"%s\" %i\n", map, sv.active);
	dp_strlcpy(com_token, "spawned", sizeof(com_token));
	if (!strcmp(map, "broken"))
		Host_Error("this map doesn't work");
	saved_clear_server();
	if (!strcmp(map, "missing"))
		return;
	saved_free(SVVM_prog);
	saved_program(SVVM_prog, "server", 5);
	clients = calloc(svs.maxclients, sizeof(client_t));
	for (i = 0;i < svs.maxclients;i++)
		clients[i].spawn_parms[i] = 7;
	free(saved.clients);
	svs.clients = saved.clients = clients;
	sv.active = true;
	sv.time = 1;
	dp_strlcpy(sv.worldbasename, map, sizeof(sv.worldbasename));
	dpsnprintf(sv.worldname, sizeof(sv.worldname), "maps/%s.bsp", map);
	dp_strlcpy(sv.lightstyles[0], "spawned", sizeof(sv.lightstyles[0]));
	dp_strlcpy(sv.lightstyles[200], "spawned", sizeof(sv.lightstyles[200]));
	dp_strlcpy(sv.model_precache[1], sv.worldname, sizeof(sv.model_precache[1]));
	sv.models[1] = SAVED_MODEL(sv.worldname);
	dp_strlcpy(sv.sound_precache[1], "spawned.wav", sizeof(sv.sound_precache[1]));
	BufStr_Set(SVVM_prog, BufStr_FindCreateReplace(SVVM_prog, 1, STRINGBUFFER_SAVED, "string"), 0, "spawned");
	World_Start(&sv.world);
	World_SetSize(&sv.world, sv.worldname, mins, maxs, SVVM_prog);
	for (i = 1;i < 5;i++)
	{
		vec3_t place = {i * 100, i * 50, i};

		oracle_saved_numbers(0, i)[i] = i;
		oracle_saved_numbers(0, i)[11] = SOLID_BSP;
		World_LinkEdict(&sv.world, SVVM_prog->edicts + i, place, place, false);
	}
	SVVM_prog->edicts[3].free = true;
}

model_t *Mod_ForName(const char *name, qbool crash, qbool checkdisk, const char *parentname)
{
	Con_Printf("load \"%s\" %i %i %s\n", name, crash, checkdisk, parentname ? parentname : "(null)");
	dp_strlcpy(com_token, "loaded", sizeof(com_token));
	return SAVED_MODEL(name);
}

// For cap_avi.c: a file that remembers what was done with it, and a video.

cvar_t vid_pixelheight;
char engineversion[128];

// What is done with the file, one after the other: writing (0) or going somewhere (1), where,
// how many bytes, and their hash.
typedef struct { fs_offset_t kind, place, size, hash; } operation_t;
static struct { operation_t *done; size_t count, space; fs_offset_t left; qbool pipe, full; unsigned char *data; size_t data_space; } disk;

static void note_operation(int kind, fs_offset_t place, fs_offset_t size, fs_offset_t hash)
{
	operation_t operation = {kind, place, size, hash};

	if (disk.count == disk.space)
		disk.done = realloc(disk.done, (disk.space = disk.space * 2 + 1024) * sizeof(operation));
	disk.done[disk.count++] = operation;
}

static int seek_video(qfile_t *file, fs_offset_t offset, int whence)
{
	fs_offset_t place = whence == SEEK_SET ? offset : file->size + offset;

	if (whence != SEEK_SET && whence != SEEK_END)
		abort();
	note_operation(1, place, 0, 0);
	if (disk.pipe || place < 0 || place > file->size)
		return -1;
	file->position = place;
	return 0;
}

fs_offset_t FS_Tell(qfile_t *file)
{
	return file->position;
}

static qbool write_less;

// Whether the last byte of what is written to small files is missing.
void oracle_write_less(qbool less)
{
	write_less = less;
}

// The disk can become full, so that only a part is written. If the space is negative, there is
// enough, but the write with this number fails.
fs_offset_t FS_Write(qfile_t *file, const void *data, size_t datasize)
{
	fs_offset_t size = disk.left < 0 ? (++disk.left ? (fs_offset_t)datasize : 0) : min((fs_offset_t)datasize, disk.left);
	size_t i, step = datasize > 1 << 20 || !disk.data_space ? 65537 : 1; // some of a large picture is enough
	uint64_t hash = 0;

	if (!file->recorded) // a demo
	{
		if (write_less && datasize)
			datasize--;
		reserve_written(datasize);
		memcpy(written.data + written.size, data, datasize);
		written.size += datasize;
		return datasize;
	}
	for (i = 0;i < datasize;i += step)
		hash = (hash ^ ((const unsigned char *)data)[i]) * 0x100000001b3ull;
	note_operation(0, file->position, datasize, hash);
	// The data of a small file is also kept.
	if (file->position + size <= (fs_offset_t)disk.data_space)
		memcpy(disk.data + file->position, data, size);
	if (disk.left > 0)
		disk.left -= size;
	else if (!disk.left && !size && datasize)
		disk.left = disk.full ? 0 : (fs_offset_t)1 << 50;
	file->position += size;
	file->size = max(file->size, file->position);
	return size;
}

// Prepares a video with a file, which has space for so many bytes. Its first bytes are kept.
// If that is none, this is a benchmark.
void oracle_prepare_video(const char *name, int width, int height, double framerate, int framestep, int soundrate,
	int screenwidth, int screenheight, float pixelheight, const char *version, qbool pipe, fs_offset_t left, size_t kept)
{
	capturevideostate_t *video = &cls.capturevideo;

	clear_temporary = true; // places in the file that aren't known
	memset(video, 0, sizeof(*video));
	dp_strlcpy(video->basename, name, sizeof(video->basename));
	video->width = width;
	video->height = height;
	video->framerate = framerate;
	video->framestep = framestep;
	video->soundrate = soundrate;
	video->outbuffer = malloc((size_t)width * height * 4 + 18);
	video->format = 9;
	vid.mode.width = screenwidth;
	vid.mode.height = screenheight;
	vid_pixelheight.value = pixelheight;
	dp_strlcpy(engineversion, version, sizeof(engineversion));
	disk.count = 0;
	disk.pipe = pipe;
	disk.left = left;
	disk.full = left >= 0;
	free(disk.data);
	disk.data = calloc(kept + 1, 1);
	disk.data_space = kept;
}

// The tables for colors.
void oracle_set_colors(const short *scale, const unsigned char *range)
{
	memcpy(cls.capturevideo.rgbtoyuvscaletable, scale, sizeof(cls.capturevideo.rgbtoyuvscaletable));
	memcpy(cls.capturevideo.yuvnormalizetable, range, sizeof(cls.capturevideo.yuvnormalizetable));
}

void oracle_add_picture(int count, unsigned char *picture)
{
	cls.capturevideo.writeVideoFrame(count, picture);
	cls.capturevideo.frame += count;
}

void oracle_add_sound(const portable_sampleframe_t *frames, size_t count)
{
	cls.capturevideo.soundsampleframe += count;
	cls.capturevideo.writeSoundFrame(frames, count);
}

void oracle_end_video(void)
{
	cls.capturevideo.writeEndVideo();
}

void oracle_print_video(void)
{
	capturevideostate_t *video = &cls.capturevideo;

	Con_Printf("error %i format %i extension %s functions %i%i%i file %i state %i\n", video->error, video->format, video->formatextension,
		!!video->writeEndVideo, !!video->writeVideoFrame, !!video->writeSoundFrame, !!video->videofile, !!video->formatspecific);
}

void oracle_free_video(void)
{
	free(cls.capturevideo.outbuffer);
	memset(&cls.capturevideo, 0, sizeof(cls.capturevideo));
}

const fs_offset_t *oracle_operations(size_t *count)
{
	*count = disk.count;
	return &disk.done->kind;
}

const unsigned char *oracle_video_data(void)
{
	return disk.data;
}

size_t oracle_recording_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(recording_t), offsetof(recording_t, height), offsetof(recording_t, framerate), offsetof(recording_t, framestep),
		offsetof(recording_t, soundrate), offsetof(recording_t, soundchannels), offsetof(recording_t, frame), offsetof(recording_t, soundsampleframe),
		offsetof(recording_t, screenwidth), offsetof(recording_t, screenheight), offsetof(recording_t, basename),
		offsetof(recording_t, outbuffer), offsetof(recording_t, rgbtoyuvscaletable), offsetof(recording_t, yuvnormalizetable),
		offsetof(recording_t, error), offsetof(recording_t, format), offsetof(recording_t, formatextension),
		offsetof(recording_t, videofile), offsetof(recording_t, writeendvideo), offsetof(recording_t, writevideoframe),
		offsetof(recording_t, writesoundframe), offsetof(recording_t, formatspecific),
		sizeof(capturevideoformat_t), sizeof(portable_sampleframe_t), PAINTBUFFER_SIZE, CAPTUREVIDEOFORMAT_AVI_I420,
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(*layout);
}

// For cl_collision.c: models that are boxes, and a client's scene with them.

cvar_t sv_debugmove;
cvar_t chase_active;
cvar_t cl_areagrid_link_SOLID_NOT;

#define BRICKS 16
#define BRICK_FIELDS 27
#define SCENE_ENTITIES 64

typedef struct brickinfo_s
{
	vec3_t bounds[3][2]; // usual, turned around the vertical axis, turned in any way
	int contents;
	int functions; // bits for which exist
}
brickinfo_t;

typedef struct sceneinfo_s
{
	int world; // the number of a model, or -1
	int numthings, numbodies, maxclients, playerentity, gamemode, debugmove, chase, linkall, patience;
	qbool quiet;
	vec3_t playermins, playermaxs;
}
sceneinfo_t;

// An entity of the server. The first ones are the players.
typedef struct thinginfo_s
{
	int model; // or -1
	vec3_t origin, angles;
	float alpha;
	int effects, flags, wanted, frame, points;
	qbool active, map, named;
}
thinginfo_t;

// What the program of the client doesn't know about its entities.
typedef struct bodyinfo_s
{
	int frame;
	float weight;
	int bones;
	qbool free;
}
bodyinfo_t;

static struct { model_t models[BRICKS]; int contents[BRICKS]; int patience; qbool quiet; prvm_edict_t edicts[SCENE_ENTITIES]; edict_engineprivate_t priv[SCENE_ENTITIES]; skeleton_t skeletons[SCENE_ENTITIES]; } bricks;

static void brick_print(const char *what, const model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton)
{
	if (!bricks.quiet)
		Con_Printf("%s %i, frame %i %a, bones %i", what, (int)(model - bricks.models),
			frameblend ? frameblend[0].subframe : -1, frameblend ? frameblend[0].lerp : 0,
			skeleton ? (int)(size_t)skeleton->relativetransforms : -1);
}

static void brick_trace(const char *what, model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, trace_t *trace, const vec3_t start, const vec3_t mins, const vec3_t maxs, const vec3_t end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	brick_print(what, model, frameblend, skeleton);
	if (!bricks.quiet)
		Con_Printf(": %a %a %a, %a %a %a, %a %a %a, %a %a %a, %x %x %x\n",
			start[0], start[1], start[2], mins[0], mins[1], mins[2], maxs[0], maxs[1], maxs[2], end[0], end[1], end[2],
			hitsupercontentsmask, skipsupercontentsmask, skipmaterialflagsmask);
	if (bricks.patience && !--bricks.patience)
		Host_Error("abandoned");
	Collision_ClipTrace_Box(trace, model->normalmins, model->normalmaxs, start, mins, maxs, end,
		hitsupercontentsmask, skipsupercontentsmask, skipmaterialflagsmask, bricks.contents[model - bricks.models], 0, NULL);
}

static void brick_trace_box(model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, struct trace_s *trace, const vec3_t start, const vec3_t boxmins, const vec3_t boxmaxs, const vec3_t end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	brick_trace("box", model, frameblend, skeleton, trace, start, boxmins, boxmaxs, end, hitsupercontentsmask, skipsupercontentsmask, skipmaterialflagsmask);
}

static void brick_trace_line(model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, struct trace_s *trace, const vec3_t start, const vec3_t end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	brick_trace("line", model, frameblend, skeleton, trace, start, vec3_origin, vec3_origin, end, hitsupercontentsmask, skipsupercontentsmask, skipmaterialflagsmask);
}

static void brick_trace_surfaces(model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, struct trace_s *trace, const vec3_t start, const vec3_t end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	brick_trace("surfaces", model, frameblend, skeleton, trace, start, vec3_origin, vec3_origin, end, hitsupercontentsmask, skipsupercontentsmask, skipmaterialflagsmask);
}

static void brick_trace_point(model_t *model, const struct frameblend_s *frameblend, const struct skeleton_s *skeleton, struct trace_s *trace, const vec3_t start, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask)
{
	brick_trace("point", model, frameblend, skeleton, trace, start, vec3_origin, vec3_origin, start, hitsupercontentsmask, skipsupercontentsmask, skipmaterialflagsmask);
}

static void brick_round_up(model_t *model, const vec3_t inmins, const vec3_t inmaxs, vec3_t outmins, vec3_t outmaxs)
{
	int i;

	brick_print("round up", model, NULL, NULL);
	for (i = 0;i < 3;i++)
	{
		outmins[i] = inmins[i] < -8 ? -32 : -4;
		outmaxs[i] = inmaxs[i] > 8 ? 32 : 4;
	}
}

static void brick_find_place(model_t *model, const vec3_t in, vec3_t out, vec_t radius)
{
	brick_print("find", model, NULL, NULL);
	VectorSet(out, in[1] + radius, in[2], in[0]);
}

void oracle_scene_models(const brickinfo_t *info, int count)
{
	int i;
	model_t *model;

	memset(cl.model_precache, 0, sizeof(cl.model_precache));
	memset(cl.csqc_model_precache, 0, sizeof(cl.csqc_model_precache));
	memset(bricks.models, 0, sizeof(bricks.models));
	for (i = 0;i < count;i++)
	{
		model = &bricks.models[i];
		VectorCopy(info[i].bounds[0][0], model->normalmins);
		VectorCopy(info[i].bounds[0][1], model->normalmaxs);
		VectorCopy(info[i].bounds[1][0], model->yawmins);
		VectorCopy(info[i].bounds[1][1], model->yawmaxs);
		VectorCopy(info[i].bounds[2][0], model->rotatedmins);
		VectorCopy(info[i].bounds[2][1], model->rotatedmaxs);
		bricks.contents[i] = info[i].contents;
		model->TraceBox = info[i].functions & 1 ? brick_trace_box : NULL;
		model->TraceLine = info[i].functions & 2 ? brick_trace_line : NULL;
		model->TraceLineAgainstSurfaces = info[i].functions & 4 ? brick_trace_surfaces : NULL;
		model->TracePoint = info[i].functions & 8 ? brick_trace_point : NULL;
		model->brush.RoundUpToHullSize = info[i].functions & 16 ? brick_round_up : NULL;
		model->brush.FindNonSolidLocation = info[i].functions & 32 ? brick_find_place : NULL;
		cl.model_precache[i + 1] = model;
		cl.csqc_model_precache[count - 1 - i] = model;
	}
	cl.model_precache[MAX_MODELS - 1] = cl.csqc_model_precache[MAX_MODELS - 1] = bricks.models;
}

// `fields` has the fields of each entity of the program. No entity is in the world afterwards.
prvm_prog_t *oracle_scene(const sceneinfo_t *info, const thinginfo_t *things, const bodyinfo_t *bodies, prvm_vec_t *fields)
{
	static const vec3_t worldmins = {-1024, -1024, -1024}, worldmaxs = {1024, 1024, 1024};
	prvm_prog_t *prog = CLVM_prog;
	entity_render_t *render;
	int i;

	things_everywhere(false);
	free(cl.entities);
	cl.entities = calloc(info->numthings, sizeof(entity_t));
	cl.max_entities = cl.num_entities = info->numthings;
	for (i = 0;i < info->numthings;i++)
	{
		render = &cl.entities[i].render;
		Matrix4x4_CreateFromQuakeEntity(&render->matrix, things[i].origin[0], things[i].origin[1], things[i].origin[2],
			things[i].angles[0], things[i].angles[1], things[i].angles[2], 1);
		Matrix4x4_Invert_Simple(&render->inversematrix, &render->matrix);
		render->model = things[i].model >= 0 ? &bricks.models[things[i].model] : NULL;
		if (render->model)
		{
			VectorAdd(things[i].origin, render->model->rotatedmins, render->mins);
			VectorAdd(things[i].origin, render->model->rotatedmaxs, render->maxs);
		}
		render->alpha = things[i].alpha;
		render->effects = things[i].effects;
		render->flags = things[i].flags;
		render->frameblend[0].subframe = things[i].frame;
		render->frameblend[0].lerp = 1;
		if (things[i].frame & 1)
		{
			render->skeleton = &bricks.skeletons[i];
			render->skeleton->relativetransforms = (matrix4x4_t *)(size_t)(1000 + i);
		}
		cl.entities[i].state_current.effects = things[i].wanted;
		cl.entities_active[i] = things[i].active;
		if (things[i].map)
			cl.brushmodel_entities[cl.num_brushmodel_entities++] = i;
		if (i > 0 && i <= info->maxclients)
		{
			scores[i - 1].frags = things[i].points;
			scores[i - 1].name[0] = things[i].named ? 'x' : 0;
		}
	}
	cl.maxclients = info->maxclients;
	cl.playerentity = info->playerentity;
	VectorCopy(info->playermins, cl.playerstandmins);
	VectorCopy(info->playermaxs, cl.playerstandmaxs);
	cl.worldmodel = info->world >= 0 ? &bricks.models[info->world] : NULL;
	original_mode = replaced_mode = info->gamemode;
	sv_debugmove.integer = info->debugmove;
	chase_active.integer = info->chase;
	cl_areagrid_link_SOLID_NOT.integer = info->linkall;
	bricks.patience = info->patience;
	bricks.quiet = info->quiet;
	difftest.state = !info->quiet;

	memset(prog, 0, sizeof(*prog));
	memset(&prog->fieldoffsets, 0xff, sizeof(prog->fieldoffsets));
	memset(bricks.edicts, 0, sizeof(bricks.edicts));
	memset(bricks.priv, 0, sizeof(bricks.priv));
	prog->num_edicts = prog->max_edicts = info->numbodies;
	prog->edicts = bricks.edicts;
	prog->edictprivate = bricks.priv;
	prog->edictsfields.fp = fields;
	prog->entityfields = BRICK_FIELDS;
	prog->fieldoffsets.solid = 0;
	prog->fieldoffsets.mins = 1;
	prog->fieldoffsets.maxs = 4;
	prog->fieldoffsets.origin = 7;
	prog->fieldoffsets.angles = 10;
	prog->fieldoffsets.avelocity = 13;
	prog->fieldoffsets.flags = 16;
	prog->fieldoffsets.owner = 17;
	prog->fieldoffsets.clipgroup = 18;
	prog->fieldoffsets.modelindex = 19;
	prog->fieldoffsets.dphitcontentsmask = 20;
	prog->fieldoffsets.absmin = 21;
	prog->fieldoffsets.absmax = 24;
	for (i = 0;i < info->numbodies;i++)
	{
		bricks.edicts[i].priv.server = &bricks.priv[i];
		bricks.edicts[i].fields.fp = fields + i * BRICK_FIELDS;
		bricks.edicts[i].free = bodies[i].free;
		bricks.priv[i].frameblend[0].subframe = bodies[i].frame;
		bricks.priv[i].frameblend[0].lerp = bodies[i].weight;
		bricks.priv[i].skeleton.relativetransforms = (matrix4x4_t *)(size_t)bodies[i].bones;
	}
	sv_areagrid_mingridsize.value = 128;
	World_SetSize(&cl.world, "scene", worldmins, worldmaxs, prog);
	return prog;
}

// After how many traces against models the frame is abandoned, or 0 for never.
void oracle_scene_patience(int patience)
{
	searches = cl.world.areagrid_stats_calls;
	bricks.patience = patience;
}

// The number of a model in the scene, or -1.
int oracle_scene_model(const model_t *model)
{
	return model ? model - bricks.models : -1;
}

entity_render_t *oracle_scene_thing(int number)
{
	return &cl.entities[number].render;
}

size_t oracle_scene_layout(size_t *out)
{
	size_t layout[] =
	{
		offsetof(entity_render_t, matrix), offsetof(entity_render_t, inversematrix), offsetof(entity_render_t, alpha),
		offsetof(entity_render_t, model), offsetof(entity_render_t, effects), offsetof(entity_render_t, flags),
		offsetof(entity_render_t, mins), offsetof(entity_render_t, maxs), offsetof(entity_render_t, frameblend), offsetof(entity_render_t, skeleton),
		offsetof(scoreboard_t, name), offsetof(scoreboard_t, frags),
		sizeof(frameblend_t), offsetof(edict_engineprivate_t, frameblend), offsetof(edict_engineprivate_t, skeleton),
		offsetof(model_t, brush.FindNonSolidLocation), offsetof(model_t, brush.RoundUpToHullSize),
		offsetof(model_t, normalmins), offsetof(model_t, yawmins), offsetof(model_t, rotatedmins),
		offsetof(model_t, TraceBox), offsetof(model_t, TraceLine),
		offsetof(prvm_prog_t, fieldoffsets.absmax), offsetof(prvm_prog_t, fieldoffsets.absmin), offsetof(prvm_prog_t, fieldoffsets.avelocity),
		offsetof(prvm_prog_t, fieldoffsets.clipgroup), offsetof(prvm_prog_t, fieldoffsets.dphitcontentsmask),
		offsetof(prvm_prog_t, fieldoffsets.modelindex), offsetof(prvm_prog_t, fieldoffsets.owner),
		sizeof(difftest_t), offsetof(difftest_t, state), sizeof(trace_t),
		MAX_EDICTS, MAX_MODELS, GAME_NEXUIZ, GAME_VORETOURNAMENT, FL_MONSTER, RENDER_EXTERIORMODEL, EF_ADDITIVE, EF_NODEPTHTEST, EF_SELECTABLE,
		MOVE_NOMONSTERS, MOVE_MISSILE, MOVE_WORLDONLY, MOVE_HITMODEL,
		SOLID_TRIGGER, SOLID_BBOX, SOLID_SLIDEBOX, SOLID_BSP, SOLID_CORPSE,
		SUPERCONTENTS_SOLID, SUPERCONTENTS_BODY, SUPERCONTENTS_CORPSE, SUPERCONTENTS_PLAYERCLIP, SUPERCONTENTS_MONSTERCLIP,
		DIFFTEST_CLIENT,
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For sv_demo.c: players whose demos are recorded.

cvar_t sv_autodemo_perclient_discardable;

void FS_RemoveOnClose(qfile_t *file)
{
	Con_Print("remove it later\n");
}

// A player of a game from oracle_new_game. `fields` gets the place of the angles, and then
// whether the game doesn't need the demo.
client_t *oracle_demo_player(int number, const char *name, const char *address, qbool can_discard, prvm_vec_t **fields)
{
	client_t *client = svs.clients + number;

	SVVM_prog->fieldoffsets.v_angle = 0;
	SVVM_prog->fieldoffsets.discardabledemo = 3;
	sv_autodemo_perclient_discardable.integer = can_discard;
	dp_strlcpy(client->name, name, sizeof(client->name));
	dp_strlcpy(client->netaddress, address, sizeof(client->netaddress));
	*fields = client->edict->fields.fp;
	return client;
}

size_t oracle_demo_layout(size_t *out)
{
	size_t layout[] =
	{
		offsetof(client_t, edict), offsetof(client_t, name), offsetof(client_t, netaddress), offsetof(client_t, sv_demo_file),
		offsetof(prvm_prog_t, fieldoffsets.v_angle), offsetof(prvm_prog_t, fieldoffsets.discardabledemo),
		MAX_QPATH, MAX_SCOREBOARDNAME, svc_disconnect, DEMOMSG_CLIENT_TO_SERVER,
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For cl_demo.c: a client whose messages say what happens.

cvar_t cl_autodemo = {CF_CLIENT, "cl_autodemo", "0", ""};
cvar_t cl_autodemo_nameformat = {CF_CLIENT, "cl_autodemo_nameformat", "0", ""};
cvar_t cl_autodemo_delete = {CF_CLIENT, "cl_autodemo_delete", "0", ""};
cvar_t cl_startdemos = {CF_CLIENT, "cl_startdemos", "1", ""};
cvar_t cl_capturevideo = {CF_CLIENT, "cl_capturevideo", "0", ""};
cvar_t cl_capturevideo_demo_stop = {CF_CLIENT, "cl_capturevideo_demo_stop", "1", ""};
cvar_t vid_vsync = {CF_CLIENT, "vid_vsync", "0", ""};
cvar_t cmdline = {CF_CLIENT, "cmdline", "engine -and more", ""};
static cmd_state_t demo_commands = {.cbuf = (cmd_buf_t *)&demo_commands};
cmd_state_t *cmd_local = &demo_commands;
keydest_t key_dest;
int key_consoleactive;
unsigned int scr_con_current;
// The version whose turn it is.
static void (*demo_stop_playback)(void);
static xcommand_t demo_stop_recording;

static void shared_command(void);

static void demo_toggle_menu(int mode)
{
	Con_Printf("menu %i\n", mode);
}

void (*MR_ToggleMenu)(int mode) = demo_toggle_menu;

void Cbuf_InsertText(cmd_state_t *cmd, const char *text)
{
	Con_Printf("%i first: %s", cmd == cmd_local, text);
}

void Cbuf_AddText(cmd_state_t *cmd, const char *text)
{
	Con_Printf("%i later: %s", cmd == cmd_local, text);
}

void Cbuf_Execute(cmd_buf_t *cbuf)
{
	Con_Printf("%i commands\n", cbuf == cmd_local->cbuf);
}

void Cmd_ExecuteString(cmd_state_t *cmd, const char *text, size_t textlen, cmd_source_t src, qbool lockmutex)
{
	Con_Printf("%i run \"%s\" %i %i %i\n", cmd != cmd_local, text, (int)textlen, src, lockmutex);
	shared_command();
}

void Cvar_SetQuick(cvar_t *var, const char *value)
{
	Con_Printf("%s = %s\n", var->name, value);
}

void Cvar_Callback(cvar_t *var)
{
	Con_Printf("changed %s, timedemo %i, restless %i\n", var->name, cls.timedemo, host.restless);
}

void NetConn_UpdateSockets(void)
{
	Con_Printf("sockets, protocol %i, state %i\n", cls.protocol, cls.state);
}

size_t Sys_TimeString(char buf[], size_t bufsize, const char *timeformat)
{
	return dpsnprintf(buf, bufsize, "now as %s", timeformat);
}

void Log_Printf(const char *logfilename, const char *fmt, ...)
{
	va_list args;
	char text[2048];

	va_start(args, fmt);
	vsnprintf(text, sizeof(text), fmt, args);
	va_end(args);
	Con_Printf("%s: %s", logfilename, text);
}

static void demo_disconnect(void)
{
	if (!demo_stop_playback) // no test of cl_demo.c
		return;
	if (cls.demoplayback)
		demo_stop_playback();
	else if (cls.demorecording)
		demo_stop_recording(cmd_local);
	cls.state = ca_disconnected;
	cls.signon = 0;
	cls.demoplayback = cls.timedemo = host.restless = cls.demopaused = false;
}

void CL_Disconnect(void)
{
	Con_Printf("disconnect, starting %i\n", cls.demostarting);
	demo_disconnect();
}

void CL_DisconnectEx(qbool kicked, const char *reason, ...)
{
	va_list args;
	char text[1024];

	va_start(args, reason);
	vsnprintf(text, sizeof(text), reason, args);
	va_end(args);
	Con_Printf("disconnect %i: %s\n", kicked, text);
	demo_disconnect();
}

// The first byte of a message is what to do.
void CL_ParseServerMessage(void)
{
	unsigned int hash = 0;
	int i;

	for (i = 0;i < cl_message.cursize;i++)
		hash = hash * 31 + cl_message.data[i];
	Con_Printf("message of %i at %i%i, %08x, angles", cl_message.cursize, cl_message.readcount, cl_message.badread, hash);
	for (i = 0;i < 6;i++)
		Con_Printf(" %08x", ((unsigned int *)cl.mviewangles)[i]);
	Con_Print("\n");
	cl_message.readcount = cl_message.cursize;
	if (cl_message.cursize < 1)
		return;
	switch (cl_message.data[0])
	{
	case 1:
		if (cls.signon < SIGNONS)
			cls.signon++;
		break;
	case svc_disconnect:
		CL_DisconnectEx(false, "end of the demo");
		break;
	case 3:
		cl.mtime[1] = cl.mtime[0];
		cl.mtime[0] += cl_message.cursize * 0.0625;
		break;
	case 4:
		Host_Error("a bad message");
	case 5:
		cl.loadcsqc = true;
		break;
	case 6:
		cls.demopaused = true;
		break;
	}
}

// Prepares a client that isn't connected. Its commands are those of one version.
void oracle_new_client(void (*init)(void), void (*stop_playback)(void), xcommand_t stop_recording, unsigned char *message, int size)
{
	free(cls.demofile);
	memset(&cls.demonum, 0, offsetof(client_static_t, demopaused) + 1 - offsetof(client_static_t, demonum));
	cls.state = ca_disconnected;
	cls.signon = 0;
	cls.protocol = PROTOCOL_DARKPLACES7;
	memset(cl.mviewangles, 0, sizeof(cl.mviewangles));
	memset(cl.viewangles, 0, sizeof(cl.viewangles));
	memset(cl.mtime, 0, sizeof(cl.mtime));
	cl.time = host.realtime = 0;
	cl.loadcsqc = false;
	sv.active = false;
	host.state = host_active;
	host.restless = false;
	key_dest = key_console;
	key_consoleactive = 3;
	scr_con_current = 100;
	memset(&cl_message, 0, sizeof(cl_message));
	cl_message.data = message;
	cl_message.maxsize = size;
	demo_stop_playback = stop_playback;
	demo_stop_recording = stop_recording;
	init();
	show_truncated = true;
	srand(5);
}

xcommand_t oracle_known_command(const char *name)
{
	int i;

	for (i = 0;i < KNOWN_COMMANDS && known_commands[i].name;i++)
		if (!strcmp(known_commands[i].name, name))
			return known_commands[i].function;
	abort();
}

// The time goes on, and the player looks around.
void oracle_move_client(double realtime, double time, const vec3_t angles)
{
	host.realtime += realtime;
	cl.time += time;
	VectorCopy(angles, cl.viewangles);
	cl.loadcsqc = false;
}

// The setting with this number.
cvar_t *oracle_demo_setting(int number)
{
	cvar_t *settings[] = {&cl_autodemo, &cl_autodemo_delete, &cl_startdemos, &cl_capturevideo_demo_stop, &cl_autodemo_nameformat};

	return settings[number];
}

void oracle_set_connection(int state, qbool server)
{
	cls.state = state;
	sv.active = server;
}

// Whether a demo is recorded (1), played (2) or paused (4), and the engine ends (8).
int oracle_demo_state(void)
{
	return cls.demorecording | cls.demoplayback << 1 | cls.demopaused << 2 | (host.state == host_shutdown) << 3;
}

// Starts a benchmark that has already run for some time.
void oracle_play_timed(double realtime, const double *speeds)
{
	cls.demoplayback = cls.timedemo = host.restless = true;
	cls.demofile = calloc(1, sizeof(qfile_t));
	open_files++;
	dp_strlcpy(cls.demoname, "fast.dem", sizeof(cls.demoname));
	host.realtime = realtime;
	cls.td_starttime = speeds[0];
	cls.td_frames = speeds[1];
	cls.td_onesecondminfps = speeds[2];
	cls.td_onesecondavgfps = speeds[3];
	cls.td_onesecondmaxfps = speeds[4];
	cls.td_onesecondavgcount = speeds[5];
}

// Prints everything that cl_demo.c changes.
void oracle_print_client(void)
{
	int i;

	Con_Printf("state %i signon %i protocol %i host %i%i keys %i %i %u random %i\n", cls.state, cls.signon, cls.protocol, host.state, host.restless,
		key_dest, key_consoleactive, scr_con_current, rand());
	Con_Printf("demo %i \"%s\" %i%i%i%i%i %i %i, track %i file %i, next message %i\n", cls.demonum, cls.demoname, cls.demorecording, cls.demoplayback, cls.demostarting,
		cls.timedemo, cls.demopaused, (int)cls.demo_lastcsprogssize, cls.demo_lastcsprogscrc, cls.forcetrack, !!cls.demofile, cl_message.cursize);
	Con_Printf("timer %a %i %a %a %a %a %a %a %i\n", cls.td_starttime, cls.td_frames, cls.td_onesecondnexttime, cls.td_onesecondframes, cls.td_onesecondrealtime,
		cls.td_onesecondminfps, cls.td_onesecondmaxfps, cls.td_onesecondavgfps, cls.td_onesecondavgcount);
	for (i = 0;i < MAX_DEMOS;i++)
		Con_Printf(" \"%s\"", cls.demos[i]);
	Con_Printf("\n%i registered\n", !!cl_autodemo.defstring + !!cl_autodemo_nameformat.defstring + !!cl_autodemo_delete.defstring + !!cl_startdemos.defstring);
}

size_t oracle_client_layout(size_t *out)
{
	size_t layout[] =
	{
		offsetof(client_static_t, demonum), offsetof(client_static_t, demos), offsetof(client_static_t, demoname),
		offsetof(client_static_t, demorecording), offsetof(client_static_t, demo_lastcsprogssize),
		offsetof(client_static_t, demo_lastcsprogscrc), offsetof(client_static_t, demoplayback), offsetof(client_static_t, demostarting),
		offsetof(client_static_t, timedemo), offsetof(client_static_t, forcetrack), offsetof(client_static_t, demofile),
		offsetof(client_static_t, td_starttime), offsetof(client_static_t, td_frames), offsetof(client_static_t, td_onesecondnexttime),
		offsetof(client_static_t, td_onesecondframes), offsetof(client_static_t, td_onesecondrealtime),
		offsetof(client_static_t, td_onesecondminfps), offsetof(client_static_t, td_onesecondmaxfps),
		offsetof(client_static_t, td_onesecondavgfps), offsetof(client_static_t, td_onesecondavgcount),
		MAX_QPATH, MAX_OSPATH, MAX_DEMOS, MAX_DEMONAME, ca_dedicated, ca_connected, SIGNONS, PROTOCOL_QUAKE, host_shutdown, src_local, key_game,
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For snd_ogg.c: a library with a format of its own, whose files say how it behaves. It
// prints how it is used. The structures are those of snd_ogg.c.

typedef struct madeup_s
{
	unsigned int magic, seed, channels, rate, frames, seek_errors, read_errors, odd_sizes;
	int64_t total;
	int tags; // -1 for a file for which the library has no list of tags
}
madeup_t;

typedef struct tags_s
{
	vorbis_comment comment;
	int count;
	char text[4096];
}
tags_t;

typedef struct decoder_s
{
	madeup_t file;
	vorbis_info info;
	tags_t tags;
	unsigned int random;
	int64_t frame;
}
decoder_t;

cvar_t snd_streaming;
cvar_t snd_streaming_length;
static int library_mode;
static qbool library_quiet;
static int open_libraries;
static _Thread_local int openings, open_decoders;

size_t oracle_ogg_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(ov_callbacks), offsetof(ov_callbacks, read_func), offsetof(ov_callbacks, seek_func), offsetof(ov_callbacks, close_func), offsetof(ov_callbacks, tell_func),
		sizeof(ogg_sync_state), offsetof(ogg_sync_state, storage), offsetof(ogg_sync_state, fill), offsetof(ogg_sync_state, returned),
		offsetof(ogg_sync_state, unsynced), offsetof(ogg_sync_state, headerbytes), offsetof(ogg_sync_state, bodybytes),
		sizeof(vorbis_info), offsetof(vorbis_info, channels), offsetof(vorbis_info, rate), offsetof(vorbis_info, bitrate_upper),
		offsetof(vorbis_info, bitrate_nominal), offsetof(vorbis_info, bitrate_lower), offsetof(vorbis_info, bitrate_window), offsetof(vorbis_info, codec_setup),
		sizeof(ogg_stream_state), offsetof(ogg_stream_state, body_storage), offsetof(ogg_stream_state, body_fill), offsetof(ogg_stream_state, body_returned),
		offsetof(ogg_stream_state, lacing_vals), offsetof(ogg_stream_state, granule_vals), offsetof(ogg_stream_state, lacing_storage),
		offsetof(ogg_stream_state, lacing_fill), offsetof(ogg_stream_state, lacing_packet), offsetof(ogg_stream_state, lacing_returned),
		offsetof(ogg_stream_state, header), offsetof(ogg_stream_state, header_fill), offsetof(ogg_stream_state, e_o_s), offsetof(ogg_stream_state, b_o_s),
		offsetof(ogg_stream_state, serialno), offsetof(ogg_stream_state, pageno), offsetof(ogg_stream_state, packetno), offsetof(ogg_stream_state, granulepos),
		sizeof(vorbis_dsp_state), offsetof(vorbis_dsp_state, vi), offsetof(vorbis_dsp_state, pcm), offsetof(vorbis_dsp_state, pcmret),
		offsetof(vorbis_dsp_state, pcm_storage), offsetof(vorbis_dsp_state, pcm_current), offsetof(vorbis_dsp_state, pcm_returned),
		offsetof(vorbis_dsp_state, preextrapolate), offsetof(vorbis_dsp_state, eofflag), offsetof(vorbis_dsp_state, lW), offsetof(vorbis_dsp_state, W),
		offsetof(vorbis_dsp_state, nW), offsetof(vorbis_dsp_state, centerW), offsetof(vorbis_dsp_state, granulepos), offsetof(vorbis_dsp_state, sequence),
		offsetof(vorbis_dsp_state, glue_bits), offsetof(vorbis_dsp_state, time_bits), offsetof(vorbis_dsp_state, floor_bits),
		offsetof(vorbis_dsp_state, res_bits), offsetof(vorbis_dsp_state, backend_state),
		sizeof(oggpack_buffer), offsetof(oggpack_buffer, endbit), offsetof(oggpack_buffer, buffer), offsetof(oggpack_buffer, ptr), offsetof(oggpack_buffer, storage),
		sizeof(vorbis_block), offsetof(vorbis_block, opb), offsetof(vorbis_block, lW), offsetof(vorbis_block, W), offsetof(vorbis_block, nW),
		offsetof(vorbis_block, pcmend), offsetof(vorbis_block, mode), offsetof(vorbis_block, eofflag), offsetof(vorbis_block, granulepos),
		offsetof(vorbis_block, sequence), offsetof(vorbis_block, vd), offsetof(vorbis_block, localstore), offsetof(vorbis_block, localtop),
		offsetof(vorbis_block, localalloc), offsetof(vorbis_block, totaluse), offsetof(vorbis_block, reap), offsetof(vorbis_block, glue_bits),
		offsetof(vorbis_block, time_bits), offsetof(vorbis_block, floor_bits), offsetof(vorbis_block, res_bits), offsetof(vorbis_block, internal),
		sizeof(vorbis_comment), offsetof(vorbis_comment, comment_lengths), offsetof(vorbis_comment, comments), offsetof(vorbis_comment, vendor),
		sizeof(OggVorbis_File), offsetof(OggVorbis_File, seekable), offsetof(OggVorbis_File, offset), offsetof(OggVorbis_File, end), offsetof(OggVorbis_File, oy),
		offsetof(OggVorbis_File, links), offsetof(OggVorbis_File, offsets), offsetof(OggVorbis_File, dataoffsets), offsetof(OggVorbis_File, serialnos),
		offsetof(OggVorbis_File, pcmlengths), offsetof(OggVorbis_File, vi), offsetof(OggVorbis_File, vc), offsetof(OggVorbis_File, pcm_offset),
		offsetof(OggVorbis_File, ready_state), offsetof(OggVorbis_File, current_serialno), offsetof(OggVorbis_File, current_link),
		offsetof(OggVorbis_File, bittrack), offsetof(OggVorbis_File, samptrack), offsetof(OggVorbis_File, os), offsetof(OggVorbis_File, vd),
		offsetof(OggVorbis_File, vb), offsetof(OggVorbis_File, callbacks),
		sizeof(ov_decode_t), sizeof(ogg_stream_persfx_t), sizeof(ogg_stream_perchannel_t),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

static unsigned int next_random(unsigned int *state)
{
	*state = *state * 1664525 + 1013904223;
	return *state >> 8;
}

// All bytes of the structure count, so that it can't be smaller than the library thinks.
static decoder_t *decoder_of(OggVorbis_File *vf)
{
	decoder_t *decoder = (decoder_t *)vf->vd.backend_state;
	unsigned char *bytes = (unsigned char *)vf;
	size_t i;

	for (i = 0;i < sizeof(*vf);i++)
		if (bytes[i] != 0xA7 && (i < offsetof(OggVorbis_File, callbacks)) && (i < offsetof(OggVorbis_File, vd.backend_state) || i >= offsetof(OggVorbis_File, vd.backend_state) + sizeof(void *)) && i >= sizeof(void *))
			abort(); // something else wrote to it
	return decoder;
}

// Reads, asks and goes somewhere, with a result that depends on all answers.
static unsigned int exercise_callbacks(void *source, const ov_callbacks *use, unsigned int *random)
{
	unsigned char bytes[64];
	unsigned int hash = 0, i, j, size, count, got;

	for (i = next_random(random) % 6;i > 0;i--)
	{
		static const int offsets[] = {0, 1, -1, 20, -20, 100, -100, 100000, -100000};
		int place = offsets[next_random(random) % 9];
		int whence = next_random(random) % 5 - 1; // -1 and 3 are wrong

		hash = hash * 31 + use->seek_func(source, place, whence);
		hash = hash * 31 + (unsigned int)use->tell_func(source);
		size = 1 + next_random(random) % 8;
		count = next_random(random) % 9;
		got = (unsigned int)use->read_func(bytes, size, count, source);
		hash = hash * 31 + got;
		if (got > count)
			abort();
		for (j = 0;j < got * size;j++)
			hash = hash * 31 + bytes[j];
	}
	return hash;
}

static int madeup_open(void *source, OggVorbis_File *vf, char *initial, long ibytes, ov_callbacks use)
{
	decoder_t *decoder = calloc(1, sizeof(*decoder));
	long size;

	if (initial || ibytes)
		abort();
	if (openings-- <= 0 || use.read_func(&decoder->file, sizeof(decoder->file), 1, source) != 1 || decoder->file.magic != 0x656e6f54)
	{
		Con_Printf("can't open\n");
		memset(vf, 0, sizeof(*vf));
		free(decoder);
		return -132;
	}
	// The rest are the tags, each with a zero at its end.
	use.seek_func(source, 0, SEEK_END);
	size = use.tell_func(source) - (long)sizeof(decoder->file);
	use.seek_func(source, sizeof(decoder->file), SEEK_SET);
	if (size < 0 || size >= (long)sizeof(decoder->tags.text) || use.read_func(decoder->tags.text, 1, size, source) != (size_t)size)
		abort();
	decoder->tags.count = decoder->file.tags;
	decoder->random = decoder->file.seed;
	decoder->info.channels = decoder->file.channels;
	decoder->info.rate = decoder->file.rate;
	memset(vf, 0xA7, sizeof(*vf));
	vf->datasource = source;
	vf->callbacks = use;
	vf->vd.backend_state = decoder;
	Con_Printf("open %x\n", exercise_callbacks(source, &use, &decoder->random));
	open_decoders++;
	return 0;
}

static int madeup_clear(OggVorbis_File *vf)
{
	decoder_t *decoder = decoder_of(vf);

	Con_Printf("clear, %x %i\n", exercise_callbacks(vf->datasource, &vf->callbacks, &decoder->random), vf->callbacks.close_func(vf->datasource));
	free(decoder);
	memset(vf, 0, sizeof(*vf));
	open_decoders--;
	return 0;
}

static vorbis_info *madeup_info(OggVorbis_File *vf, int link)
{
	Con_Printf("info %i\n", link);
	return &decoder_of(vf)->info;
}

static vorbis_comment *madeup_comment(OggVorbis_File *vf, int link)
{
	decoder_t *decoder = decoder_of(vf);

	Con_Printf("comment %i\n", link);
	return decoder->tags.count < 0 ? NULL : &decoder->tags.comment;
}

static char *madeup_query(vorbis_comment *vc, const char *tag, int count)
{
	tags_t *tags = (tags_t *)vc;
	char *text = tags->text;
	int i;

	Con_Printf("tag %s %i\n", tag, count);
	for (i = 0;i < tags->count;i++, text += strlen(text) + 1)
		if (!strncmp(text, tag, strlen(tag)) && text[strlen(tag)] == '=')
			return text + strlen(tag) + 1;
	return NULL;
}

static int64_t madeup_total(OggVorbis_File *vf, int link)
{
	Con_Printf("total %i\n", link);
	return decoder_of(vf)->file.total;
}

static int madeup_seek(OggVorbis_File *vf, int64_t frame)
{
	decoder_t *decoder = decoder_of(vf);
	int result = 0;

	if (frame < 0 || frame > decoder->file.frames)
		result = -131;
	else if (decoder->file.seek_errors && next_random(&decoder->random) % decoder->file.seek_errors == 0)
		result = 1; // the real library only has negative ones
	else
		decoder->frame = frame;
	if (!library_quiet)
		Con_Printf("seek %i: %i\n", (int)frame, result);
	return result;
}

static long madeup_read(OggVorbis_File *vf, char *buffer, int length, int bigendian, int word, int sgned, int *bitstream)
{
	decoder_t *decoder = decoder_of(vf);
	unsigned int channels = decoder->file.channels, i, x;
	int64_t left = (decoder->file.frames - decoder->frame) * 2 * channels, count;
	short sample;

	if (bigendian != mem_bigendian || word != 2 || sgned != 1)
		abort();
	if (!library_quiet)
		Con_Printf("read %i, bitstream %i: ", length, *bitstream);
	*bitstream = next_random(&decoder->random) % 3;
	if (length <= 0)
		count = -131;
	else if (left > 0 && decoder->file.read_errors && next_random(&decoder->random) % decoder->file.read_errors == 0)
		count = -3;
	else
	{
		count = (1 + next_random(&decoder->random) % 4096) * 2 * channels;
		if (decoder->file.odd_sizes && next_random(&decoder->random) % decoder->file.odd_sizes == 0)
			count += 1 + next_random(&decoder->random) % 3; // as with parts that have other channels
		count = min(count, left);
		count = min(count, length);
		for (i = 0;i + 1 < count;i += 2)
		{
			x = ((unsigned int)decoder->frame * 2 * channels + i) * 0x9E3779B1u + decoder->file.seed;
			sample = (x ^ x >> 15) & 0xffff;
			memcpy(buffer + i, &sample, 2);
		}
		if (count & 1)
			buffer[count - 1] = 77;
		decoder->frame += count / (2 * channels);
	}
	if (!library_quiet)
		Con_Printf("%i\n", (int)count);
	return (long)count;
}

static const struct { const char *name; void *function; } madeup_functions[] =
{
	{"ov_clear", (void *)madeup_clear}, {"ov_info", (void *)madeup_info}, {"ov_comment", (void *)madeup_comment},
	{"ov_open_callbacks", (void *)madeup_open}, {"ov_pcm_seek", (void *)madeup_seek}, {"ov_pcm_total", (void *)madeup_total},
	{"ov_read", (void *)madeup_read}, {"vorbis_comment_query", (void *)madeup_query},
};

// For cap_ogg.c: libraries that print how they are used. What they return is random. The
// structures are those of cap_ogg.c.

typedef struct
{
	unsigned char *header;
	long header_len;
	unsigned char *body;
	long body_len;
}
ogg_page;

typedef struct
{
	unsigned char *packet;
	long bytes;
	long b_o_s;
	long e_o_s;
	int64_t granulepos;
	int64_t packetno;
}
ogg_packet;

typedef struct
{
	int y_width;
	int y_height;
	int y_stride;
	int uv_width;
	int uv_height;
	int uv_stride;
	unsigned char *y;
	unsigned char *u;
	unsigned char *v;
}
yuv_buffer;

typedef struct
{
	uint32_t width;
	uint32_t height;
	uint32_t frame_width;
	uint32_t frame_height;
	uint32_t offset_x;
	uint32_t offset_y;
	uint32_t fps_numerator;
	uint32_t fps_denominator;
	uint32_t aspect_numerator;
	uint32_t aspect_denominator;
	int colorspace;
	int target_bitrate;
	int quality;
	int quick_p;
	unsigned char version_major;
	unsigned char version_minor;
	unsigned char version_subminor;
	void *codec_setup;
	int dropframes_p;
	int keyframe_auto_p;
	uint32_t keyframe_frequency;
	uint32_t keyframe_frequency_force;
	uint32_t keyframe_data_target_bitrate;
	int32_t keyframe_auto_threshold;
	uint32_t keyframe_mindistance;
	int32_t noise_sensitivity;
	int32_t sharpness;
	int pixelformat;
}
theora_info;

typedef struct
{
	theora_info *i;
	int64_t granulepos;
	void *internal_encode;
	void *internal_decode;
}
theora_state;

static struct
{
	unsigned int random;
	int missing; // the library that isn't there, or -1
	int failing; // the function that fails, from 1 to 3, or 0
	qbool errors, quiet;
	int objects; // how many are in use
}
maker;

static unsigned int maker_random(unsigned int below)
{
	maker.random = maker.random * 1103515245 + 12345;
	return (maker.random >> 8) % below;
}

static unsigned int maker_hash(const void *data, size_t size)
{
	const unsigned char *bytes = data;
	unsigned int hash = 2166136261u;

	if (maker.quiet)
		return 0;
	while (size--)
		hash = (hash ^ *bytes++) * 16777619;
	return hash;
}

#define SAY(...) do { if (!maker.quiet) Con_Printf(__VA_ARGS__); } while (0)

static void *maker_new(size_t size)
{
	maker.objects++;
	return calloc(1, size);
}

static void maker_free(void *data)
{
	if (data)
		maker.objects--;
	free(data);
}

static void maker_packet(ogg_packet *op, int last)
{
	static unsigned char data[600];
	size_t i;

	op->bytes = 1 + maker_random(sizeof(data));
	for (i = 0;i < (size_t)op->bytes;i++)
		data[i] = maker.quiet ? 0 : maker_random(256);
	op->packet = data;
	op->b_o_s = 0;
	op->e_o_s = last;
	op->granulepos = maker_random(100);
	op->packetno = maker_random(1000);
}

static int made_ogg_stream_init(ogg_stream_state *os, int serialno)
{
	SAY("stream %i\n", serialno);
	memset(os, 0, sizeof(*os));
	os->serialno = serialno;
	os->body_data = maker_new(70000);
	return 0;
}

static int made_ogg_stream_clear(ogg_stream_state *os)
{
	SAY("clear stream %li with %li\n", os->serialno, os->lacing_fill);
	maker_free(os->body_data);
	memset(os, 0, sizeof(*os));
	return 0;
}

static int made_ogg_stream_packetin(ogg_stream_state *os, ogg_packet *op)
{
	SAY("stream %li gets %li: %08x, %li %li %i %i\n", os->serialno, op->bytes, maker_hash(op->packet, op->bytes), op->b_o_s, op->e_o_s,
		(int)op->granulepos, (int)op->packetno);
	os->lacing_fill++;
	os->granulepos += op->granulepos;
	// The last page can't be used any more.
	memset(os->header, 0xEE, sizeof(os->header));
	memset(os->body_data, 0xEE, 2000);
	return 0;
}

static int maker_page(ogg_stream_state *os, ogg_page *og, long packets)
{
	size_t i;

	os->b_o_s = 1;
	os->lacing_fill -= packets;
	og->header = os->header;
	og->header_len = 27 + maker_random(256);
	og->body = os->body_data;
	og->body_len = maker_random(8) ? maker_random(3000) : maker_random(4) ? maker_random(65307 - 282) : 65307 - og->header_len;
	for (i = 0;i < (size_t)og->header_len;i++)
		og->header[i] = maker.quiet ? 0 : maker_random(256);
	memcpy(og->header + 6, &os->granulepos, sizeof(os->granulepos));
	for (i = 0;i < (size_t)og->body_len;i += 1 + i / 16)
		og->body[i] = maker_random(256);
	return 1;
}

static int made_ogg_stream_pageout(ogg_stream_state *os, ogg_page *og)
{
	SAY("page of %li with %li?\n", os->serialno, os->lacing_fill);
	if (!os->lacing_fill || (os->b_o_s && maker_random(3)))
		return 0;
	return maker_page(os, og, 1 + maker_random(os->lacing_fill));
}

static int made_ogg_stream_flush(ogg_stream_state *os, ogg_page *og)
{
	SAY("rest of %li with %li\n", os->serialno, os->lacing_fill);
	if (!os->lacing_fill)
		return maker.errors ? -1 : 0;
	return maker_page(os, og, 1 + maker_random(os->lacing_fill));
}

static int64_t made_ogg_page_granulepos(ogg_page *og)
{
	int64_t position;

	memcpy(&position, og->header + 6, sizeof(position));
	SAY("position of a page with %li and %li: %i\n", og->header_len, og->body_len, (int)position);
	return position;
}

static void made_vorbis_info_init(vorbis_info *vi)
{
	SAY("sound info\n");
	memset(vi, 0, sizeof(*vi));
	vi->codec_setup = maker_new(1);
}

static void made_vorbis_info_clear(vorbis_info *vi)
{
	SAY("clear sound info with %i %li\n", vi->channels, vi->rate);
	maker_free(vi->codec_setup);
	memset(vi, 0, sizeof(*vi));
}

static int made_vorbis_encode_init_vbr(vorbis_info *vi, long channels, long rate, float base_quality)
{
	SAY("sound with %li channels, rate %li, quality %a\n", channels, rate, base_quality);
	vi->channels = channels;
	vi->rate = rate;
	return maker.failing == 1 ? -1 : 0;
}

static void made_comment_init(vorbis_comment *vc)
{
	SAY("comment\n");
	memset(vc, 0, sizeof(*vc));
	vc->vendor = maker_new(1);
}

static void made_comment_clear(vorbis_comment *vc)
{
	SAY("clear comment\n");
	maker_free(vc->vendor);
	memset(vc, 0, sizeof(*vc));
}

// The structures have to stay where they are.
static void maker_check(vorbis_dsp_state *v)
{
	if (v->backend_state != v || v->vi->channels < 1)
		abort();
}

static int made_vorbis_analysis_init(vorbis_dsp_state *v, vorbis_info *vi)
{
	SAY("start sound\n");
	memset(v, 0, sizeof(*v));
	if (maker.failing == 2)
		return 1;
	v->vi = vi;
	v->backend_state = v;
	v->pcm = maker_new(vi->channels * sizeof(float *));
	return 0;
}

static void made_vorbis_dsp_clear(vorbis_dsp_state *v)
{
	int i;

	SAY("clear sound\n");
	if (v->pcm)
	{
		maker_check(v);
		for (i = 0;i < v->vi->channels;i++)
			maker_free(v->pcm[i]);
		maker_free(v->pcm);
	}
	memset(v, 0, sizeof(*v));
}

static int made_vorbis_block_init(vorbis_dsp_state *v, vorbis_block *vb)
{
	SAY("block\n");
	memset(vb, 0, sizeof(*vb));
	vb->vd = v;
	vb->internal = maker_new(1);
	return 0;
}

static int made_vorbis_block_clear(vorbis_block *vb)
{
	SAY("clear block\n");
	maker_free(vb->internal);
	memset(vb, 0, sizeof(*vb));
	return 0;
}

static int made_vorbis_commentheader_out(vorbis_comment *vc, ogg_packet *op)
{
	abort();
}

static int made_vorbis_analysis_headerout(vorbis_dsp_state *v, vorbis_comment *vc, ogg_packet *op, ogg_packet *op_comm, ogg_packet *op_code)
{
	SAY("sound headers\n");
	maker_check(v);
	if (!vc->vendor)
		abort();
	maker_packet(op, 0);
	maker_packet(op_comm, 0);
	maker_packet(op_code, 0);
	return 0;
}

static float **made_vorbis_analysis_buffer(vorbis_dsp_state *v, int vals)
{
	int i;

	SAY("space for %i samples\n", vals);
	maker_check(v);
	for (i = 0;i < v->vi->channels;i++)
	{
		if (vals > v->pcm_storage)
		{
			maker_free(v->pcm[i]);
			v->pcm[i] = maker_new(vals * sizeof(float));
		}
		if (!maker.quiet)
			memset(v->pcm[i], 0xEE, vals * sizeof(float));
	}
	v->pcm_storage = max(v->pcm_storage, vals);
	return v->pcm;
}

static int made_vorbis_analysis_wrote(vorbis_dsp_state *v, int vals)
{
	int i;

	SAY("wrote %i:", vals);
	maker_check(v);
	for (i = 0;i < v->vi->channels && vals;i++)
		SAY(" %08x", maker_hash(v->pcm[i], vals * sizeof(float)));
	SAY("\n");
	v->pcm_current = maker_random(4);
	return 0;
}

static int made_vorbis_analysis_blockout(vorbis_dsp_state *v, vorbis_block *vb)
{
	SAY("block?\n");
	maker_check(v);
	if (vb->vd != v)
		abort();
	if (!v->pcm_current)
		return maker_random(2) ? 0 : -1;
	v->pcm_current--;
	return 1;
}

static int made_vorbis_analysis(vorbis_block *vb, ogg_packet *op)
{
	SAY("analyze %i\n", op != NULL);
	return 0;
}

static int made_vorbis_bitrate_addblock(vorbis_block *vb)
{
	SAY("add block\n");
	vb->vd->pcm_returned = maker_random(3);
	return 0;
}

static int made_vorbis_bitrate_flushpacket(vorbis_dsp_state *vd, ogg_packet *op)
{
	SAY("sound packet?\n");
	if (!vd->pcm_returned)
		return 0;
	vd->pcm_returned--;
	maker_packet(op, 0);
	return 1;
}

static double made_vorbis_granule_time(vorbis_dsp_state *v, int64_t granulepos)
{
	maker_check(v);
	SAY("sound time %i\n", (int)granulepos);
	return (granulepos / 16) / 4.0;
}

static void made_theora_info_init(theora_info *c)
{
	SAY("picture info\n");
	memset(c, maker_random(256), sizeof(*c));
	c->codec_setup = maker_new(1);
}

static void made_theora_info_clear(theora_info *c)
{
	SAY("clear picture info\n");
	maker_free(c->codec_setup);
	memset(c, 0, sizeof(*c));
}

static int made_theora_encode_init(theora_state *th, theora_info *ti)
{
	SAY("pictures %u %u %u %u %u %u, %u/%u %u/%u, %i %i %i %i %i %i %i, %i %i %u %u %u %i %u %i %i %i\n", ti->width, ti->height, ti->frame_width,
		ti->frame_height, ti->offset_x, ti->offset_y, ti->fps_numerator, ti->fps_denominator, ti->aspect_numerator, ti->aspect_denominator,
		ti->colorspace, ti->target_bitrate, ti->quality, ti->quick_p, ti->version_major, ti->version_minor, ti->version_subminor,
		ti->dropframes_p, ti->keyframe_auto_p, ti->keyframe_frequency, ti->keyframe_frequency_force, ti->keyframe_data_target_bitrate,
		ti->keyframe_auto_threshold, ti->keyframe_mindistance, ti->noise_sensitivity, ti->sharpness, ti->pixelformat);
	if (maker.failing == 3)
		return -1;
	memset(th, 0, sizeof(*th));
	th->internal_encode = maker_new(sizeof(int));
	th->internal_decode = th;
	return 0;
}

static void made_theora_clear(theora_state *th)
{
	SAY("clear pictures\n");
	maker_free(th->internal_encode);
	memset(th, 0, sizeof(*th));
}

static int made_theora_encode_YUVin(theora_state *th, yuv_buffer *yuv)
{
	if (th->internal_decode != th)
		abort();
	SAY("picture %i %i %i %i %i %i: %08x %08x %08x\n", yuv->y_width, yuv->y_height, yuv->y_stride, yuv->uv_width, yuv->uv_height, yuv->uv_stride,
		maker_hash(yuv->y, yuv->y_stride * yuv->y_height), maker_hash(yuv->u, yuv->uv_stride * yuv->uv_height),
		maker_hash(yuv->v, yuv->uv_stride * yuv->uv_height));
	*(int *)th->internal_encode = maker_random(3);
	return 0;
}

static int made_theora_encode_packetout(theora_state *th, int last_p, ogg_packet *op)
{
	int *left = th->internal_encode;

	SAY("picture packet, last %i?\n", last_p);
	if (!*left)
		return 0;
	--*left;
	maker_packet(op, last_p);
	return 1;
}

static int made_theora_encode_header(theora_state *th, ogg_packet *op)
{
	SAY("picture header\n");
	if (th->internal_decode != th)
		abort();
	maker_packet(op, 0);
	return 0;
}

static int made_theora_encode_comment(vorbis_comment *tc, ogg_packet *op)
{
	SAY("picture comment\n");
	if (!tc->vendor)
		abort();
	maker_packet(op, 0);
	return 0;
}

static int made_theora_encode_tables(theora_state *th, ogg_packet *op)
{
	SAY("picture tables\n");
	maker_packet(op, 0);
	return 0;
}

static double made_theora_granule_time(theora_state *th, int64_t granulepos)
{
	SAY("picture time %i\n", (int)granulepos);
	return (granulepos / 16) / 4.0;
}

static int made_theora_control(theora_state *th, int req, void *buf, size_t buf_sz)
{
	int *value = buf;

	SAY("control %i %i %i\n", req, *value, (int)buf_sz);
	*value = maker_random(3) != 0;
	return 0;
}

static const struct { const char *name; void *function; } maker_functions[] =
{
	{"ogg_stream_packetin", (void *)made_ogg_stream_packetin},
	{"ogg_stream_pageout", (void *)made_ogg_stream_pageout},
	{"ogg_stream_flush", (void *)made_ogg_stream_flush},
	{"ogg_stream_init", (void *)made_ogg_stream_init},
	{"ogg_stream_clear", (void *)made_ogg_stream_clear},
	{"ogg_page_granulepos", (void *)made_ogg_page_granulepos},
	{"vorbis_encode_init_vbr", (void *)made_vorbis_encode_init_vbr},
	{"vorbis_info_init", (void *)made_vorbis_info_init},
	{"vorbis_info_clear", (void *)made_vorbis_info_clear},
	{"vorbis_comment_init", (void *)made_comment_init},
	{"vorbis_comment_clear", (void *)made_comment_clear},
	{"vorbis_block_init", (void *)made_vorbis_block_init},
	{"vorbis_block_clear", (void *)made_vorbis_block_clear},
	{"vorbis_dsp_clear", (void *)made_vorbis_dsp_clear},
	{"vorbis_analysis_init", (void *)made_vorbis_analysis_init},
	{"vorbis_commentheader_out", (void *)made_vorbis_commentheader_out},
	{"vorbis_analysis_headerout", (void *)made_vorbis_analysis_headerout},
	{"vorbis_analysis_buffer", (void *)made_vorbis_analysis_buffer},
	{"vorbis_analysis_wrote", (void *)made_vorbis_analysis_wrote},
	{"vorbis_analysis_blockout", (void *)made_vorbis_analysis_blockout},
	{"vorbis_analysis", (void *)made_vorbis_analysis},
	{"vorbis_bitrate_addblock", (void *)made_vorbis_bitrate_addblock},
	{"vorbis_bitrate_flushpacket", (void *)made_vorbis_bitrate_flushpacket},
	{"vorbis_granule_time", (void *)made_vorbis_granule_time},
	{"theora_info_init", (void *)made_theora_info_init},
	{"theora_info_clear", (void *)made_theora_info_clear},
	{"theora_comment_init", (void *)made_comment_init},
	{"theora_comment_clear", (void *)made_comment_clear},
	{"theora_encode_init", (void *)made_theora_encode_init},
	{"theora_encode_YUVin", (void *)made_theora_encode_YUVin},
	{"theora_encode_packetout", (void *)made_theora_encode_packetout},
	{"theora_encode_header", (void *)made_theora_encode_header},
	{"theora_encode_comment", (void *)made_theora_encode_comment},
	{"theora_encode_tables", (void *)made_theora_encode_tables},
	{"theora_clear", (void *)made_theora_clear},
	{"theora_granule_time", (void *)made_theora_granule_time},
	{"theora_control", (void *)made_theora_control},
};

// `missing` is the library that isn't there, or -1, and `failing` the function that fails.
void oracle_set_encoder(unsigned int seed, int missing, int failing, qbool errors, qbool quiet)
{
	maker.random = seed;
	maker.missing = missing;
	maker.failing = failing;
	maker.errors = errors;
	maker.quiet = quiet;
}

int oracle_encoder_objects(void)
{
	return maker.objects;
}

void oracle_set_speakers(int count)
{
	cls.capturevideo.soundchannels = count;
}

size_t oracle_encoder_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(ogg_page), offsetof(ogg_page, body), offsetof(ogg_page, body_len),
		sizeof(ogg_packet), offsetof(ogg_packet, e_o_s), offsetof(ogg_packet, granulepos), offsetof(ogg_packet, packetno),
		sizeof(yuv_buffer), offsetof(yuv_buffer, uv_width), offsetof(yuv_buffer, y), offsetof(yuv_buffer, v),
		sizeof(theora_info), offsetof(theora_info, colorspace), offsetof(theora_info, quick_p), offsetof(theora_info, codec_setup),
		offsetof(theora_info, keyframe_mindistance), offsetof(theora_info, pixelformat),
		sizeof(theora_state), offsetof(theora_state, granulepos), offsetof(theora_state, internal_decode),
		sizeof(ogg_stream_state), sizeof(vorbis_dsp_state), sizeof(vorbis_block), sizeof(vorbis_info), sizeof(vorbis_comment),
		CAPTUREVIDEOFORMAT_OGG_VORBIS_THEORA,
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(*layout);
}

// For snd_xmp.c: a library with a format of its own, whose files say how it behaves.

typedef struct tune_s
{
	unsigned int magic, seed;
	int parts; // how often it can be played before it ends, or -1
	int failing; // 1 to 3: which step to play it fails
}
tune_t;

typedef struct tuner_s
{
	tune_t tune;
	struct xmp_module module;
	unsigned int random;
	qbool loaded, started;
}
tuner_t;

static struct { const char *version; unsigned int number; int tuners, left; } tuning = {"4.6.0", 0x040600, 0, 1 << 30};

static void *tuner_create(void)
{
	SAY("create, %i left\n", tuning.left);
	if (tuning.left <= 0)
		return NULL;
	tuning.left--;
	tuning.tuners++;
	return calloc(1, sizeof(tuner_t));
}

static void tuner_free(tuner_t *tuner)
{
	SAY("free, loaded %i, started %i\n", tuner->loaded, tuner->started);
	tuning.tuners--;
	free(tuner);
}

static int tuner_load(tuner_t *tuner, const void *data, long size)
{
	SAY("load %li bytes: %08x\n", size, maker_hash(data, size));
	if (size < (long)sizeof(tune_t))
		return -3;
	memcpy(&tuner->tune, data, sizeof(tune_t));
	if (tuner->tune.magic != 0x454E5554)
		return -4;
	tuner->random = tuner->tune.seed;
	tuner->loaded = true;
	dpsnprintf(tuner->module.name, sizeof(tuner->module.name), "tune %u", tuner->tune.seed);
	dpsnprintf(tuner->module.type, sizeof(tuner->module.type), "made up, %li bytes", size);
	tuner->module.pat = 1;
	tuner->module.trk = 2;
	tuner->module.chn = 3;
	tuner->module.ins = 4;
	tuner->module.smp = 5;
	tuner->module.spd = 6;
	tuner->module.bpm = 7;
	tuner->module.len = 8;
	tuner->module.rst = 9;
	tuner->module.gvl = 10;
	return 0;
}

static void tuner_release(tuner_t *tuner)
{
	SAY("release, loaded %i\n", tuner->loaded);
	tuner->loaded = false;
}

static void tuner_info(tuner_t *tuner, struct xmp_module_info *info)
{
	SAY("info\n");
	memset(info, 0xEE, sizeof(*info));
	info->mod = &tuner->module;
}

static int tuner_start(tuner_t *tuner, int rate, int format)
{
	SAY("start %i %i\n", rate, format);
	if (tuner->tune.failing == 1)
		return -7;
	tuner->started = true;
	return 0;
}

static int tuner_play(tuner_t *tuner, void *buffer, int size, int loop)
{
	unsigned char *bytes = buffer;
	int i;

	SAY("play %i, %i, %i left\n", size, loop, tuner->tune.parts);
	if (!tuner->started)
		return -8;
	if (!buffer)
		return 0;
	if (!tuner->tune.parts)
	{
		// A part of it is changed anyway.
		memset(buffer, 0xEE, size / 3);
		return -1;
	}
	if (tuner->tune.parts > 0)
		tuner->tune.parts--;
	for (i = 0;i < size;i++)
	{
		tuner->random = tuner->random * 1103515245 + 12345;
		bytes[i] = tuner->random >> 16;
	}
	return 0;
}

static void tuner_end(tuner_t *tuner)
{
	SAY("end, started %i\n", tuner->started);
	tuner->started = false;
}

static int tuner_set(tuner_t *tuner, int what, int value)
{
	SAY("set %i to %i\n", what, value);
	return tuner->tune.failing == 1 + what ? -8 : 0;
}

static int tuner_unused(void *tuner)
{
	abort();
}

static const struct { const char *name; void *place; } tuner_symbols[] =
{
	{"xmp_version", &tuning.version}, {"xmp_vercode", &tuning.number}, {"xmp_create_context", (void *)tuner_create},
	{"xmp_free_context", (void *)tuner_free}, {"xmp_load_module_from_memory", (void *)tuner_load}, {"xmp_release_module", (void *)tuner_release},
	{"xmp_get_module_info", (void *)tuner_info}, {"xmp_start_player", (void *)tuner_start}, {"xmp_play_frame", (void *)tuner_unused},
	{"xmp_play_buffer", (void *)tuner_play}, {"xmp_get_frame_info", (void *)tuner_unused}, {"xmp_end_player", (void *)tuner_end},
	{"xmp_get_player", (void *)tuner_unused}, {"xmp_set_player", (void *)tuner_set},
};

// The version of the made-up library, and how many players it can still make. Returns how
// many haven't been freed.
int oracle_set_tuner(unsigned int version, int left)
{
	tuning.number = version;
	tuning.left = left;
	return tuning.tuners;
}

int S_GetSoundRate(void)
{
	return snd_renderbuffer->format.speed;
}

int S_GetSoundChannels(void)
{
	return snd_renderbuffer->format.channels;
}

int S_GetSoundWidth(void)
{
	return snd_renderbuffer->format.width;
}

size_t oracle_tuner_layout(size_t *out)
{
	size_t layout[] =
	{
		offsetof(struct xmp_module, type), offsetof(struct xmp_module, pat), offsetof(struct xmp_module, trk), offsetof(struct xmp_module, chn),
		offsetof(struct xmp_module, ins), offsetof(struct xmp_module, smp), offsetof(struct xmp_module, spd), offsetof(struct xmp_module, bpm),
		offsetof(struct xmp_module, len), offsetof(struct xmp_module, rst), offsetof(struct xmp_module, gvl),
		sizeof(struct xmp_module_info), offsetof(struct xmp_module_info, vol_base), offsetof(struct xmp_module_info, mod),
		offsetof(struct xmp_module_info, comment), offsetof(struct xmp_module_info, num_sequences), offsetof(struct xmp_module_info, seq_data),
		sizeof(xmp_stream_persfx_t), sizeof(xmp_stream_perchannel_t),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(*layout);
}

// What the engine mixes.
void oracle_set_mixer(int speed, int width, int channels)
{
	snd_renderbuffer->format.speed = speed;
	snd_renderbuffer->format.width = width;
	snd_renderbuffer->format.channels = channels;
}

// There are 0 to 2 libraries that a test makes up, or 3 for the real ones, or 4 for those of
// cap_ogg.c and snd_xmp.c.
void oracle_set_library(int mode)
{
	library_mode = mode;
}

// Whether the library doesn't say where it goes and what it reads.
void oracle_set_library_quiet(qbool quiet)
{
	library_quiet = quiet;
}

int oracle_open_libraries(void)
{
	return open_libraries;
}

// How many times a file can be opened in this thread, and how many are open.
int oracle_set_openings(int count)
{
	openings = count;
	return open_decoders;
}

void oracle_set_streaming(int streaming, float length)
{
	snd_streaming.integer = streaming;
	snd_streaming_length.value = length;
}

qbool Sys_LoadDependency(const char **dllnames, dllhandle_t *handle, const dllfunction_t *fcts)
{
	const dllfunction_t *function;
	void *library = NULL;
	int i;

	Con_Printf("load");
	for (i = 0;dllnames[i];i++)
	{
		Con_Printf(" %s", dllnames[i]);
#ifdef WIN32
		if (library_mode == 3 && !library)
			library = (void *)LoadLibrary(dllnames[i]);
#else
		if (library_mode == 3 && !library)
			library = dlopen(dllnames[i], RTLD_LAZY | RTLD_GLOBAL);
#endif
	}
	// The second one is libvorbisfile.
	if (library_mode == 2 || (library_mode == 1 && strncmp(fcts->name, "ov_", 3)))
		library = &library_mode;
	if (library_mode == 4)
		library = open_libraries == maker.missing ? NULL : &library_mode;
	Con_Printf(", known %i:", *handle != NULL);
	for (function = fcts;function->name;function++)
	{
		*function->funcvariable = NULL;
		Con_Printf(" %s", function->name);
		if (!library)
			continue;
		if (library_mode == 3)
#ifdef WIN32
			*function->funcvariable = (void *)GetProcAddress((HMODULE)library, function->name);
#else
			*function->funcvariable = dlsym(library, function->name);
#endif
		else if (library_mode == 4)
		{
			for (i = 0;i < (int)(sizeof(maker_functions) / sizeof(*maker_functions));i++)
				if (!strcmp(maker_functions[i].name, function->name))
					*function->funcvariable = maker_functions[i].function;
			for (i = 0;i < (int)(sizeof(tuner_symbols) / sizeof(*tuner_symbols));i++)
				if (!strcmp(tuner_symbols[i].name, function->name))
					*function->funcvariable = tuner_symbols[i].place;
		}
		else
			for (i = 0;i < 8;i++)
				if (!strcmp(madeup_functions[i].name, function->name))
					*function->funcvariable = madeup_functions[i].function;
		if (!*function->funcvariable)
			abort();
	}
	Con_Printf("\n");
	if (!library)
		return false;
	*handle = (dllhandle_t)library;
	open_libraries++;
	return true;
}

// The real ones stay open, as they do if something else uses them.
void Sys_FreeLibrary(dllhandle_t *handle)
{
	Con_Printf("free %i\n", *handle != NULL);
	if (*handle)
		open_libraries--;
	*handle = NULL;
}

// For cd_shared.c: files that exist, and channels that print what happens to them.

cvar_t bgmvolume;
static struct { char names[4096]; float position; } music;

// The names have a line break before and after them.
void oracle_set_music(const char *names, float position, float volume)
{
	dp_strlcpy(music.names, names, sizeof(music.names));
	music.position = position;
	bgmvolume.value = volume;
}

// Only prints a name if it is another one than before, because the original asks twice.
const char *FS_FileExists(const char *filename)
{
	char name[MAX_QPATH + 2];
	int i;

	if (strcmp(asked_name, filename))
		Con_Printf("exists %s\n", filename);
	dp_strlcpy(asked_name, filename, sizeof(asked_name));
	dpsnprintf(name, sizeof(name), "\n%s\n", filename);
	for (i = 0;i < 8;i++)
		if (files[i].data && !strcmp(files[i].name, filename))
			return files[i].name;
	return strstr(music.names, name);
}

int S_StartSound_StartPosition_Flags(int entnum, int entchannel, sfx_t *sfx, vec3_t origin, float fvol, float attenuation, float startposition, int flags, float fspeed)
{
	float values[] = {origin[0], origin[1], origin[2], fvol, attenuation, startposition, fspeed};

	Con_Printf("start %i %i, sound %i, flags %i, ", entnum, entchannel, sfx != NULL, flags);
	print_floats("at", values, 7);
	return video_channel;
}

qbool S_SetChannelFlag(unsigned int ch_ind, unsigned int flag, qbool value)
{
	Con_Printf("channel %u, flag %u to %i\n", ch_ind, flag, value);
	return true;
}

void S_SetChannelVolume(unsigned int ch_ind, float fvol)
{
	Con_Printf("channel %u, volume to %a\n", ch_ind, fvol);
}

float S_GetChannelPosition(unsigned int ch_ind)
{
	Con_Printf("place of channel %u\n", ch_ind);
	return music.position;
}

// For cvar.c: the console of a player on a server, with three programs that have settings as
// global variables.

char *_Mem_strdup(mempool_t *pool, const char *s, const char *filename, int fileline)
{
	size_t size = strlen(s) + 1;

	return memcpy(_Mem_Alloc(pool, NULL, size, 16, filename, fileline), s, size);
}

cvar_t sv_disablenotify = {CF_SERVER, "sv_disablenotify", "0", ""};

qbool Cmd_Exists(cmd_state_t *cmd, const char *cmd_name)
{
	return cmd == cmd_local && !strncmp(cmd_name, "cmd", 3);
}

void SV_BroadcastPrintf(const char *fmt, ...)
{
	va_list args;
	char text[1 << 15];

	va_start(args, fmt);
	vsnprintf(text, sizeof(text), fmt, args);
	va_end(args);
	Con_Printf("everyone: %s", text);
}

void CL_SetInfo(const char *key, const char *value, qbool send, qbool allowstarkey, qbool allowmodel, qbool quiet)
{
	Con_Printf("info %s = %s, %i %i %i %i\n", key, value, send, allowstarkey, allowmodel, quiet);
}

#define SETTING_GLOBALS 16
#define SETTING_TEXTS 16
static prvm_vec_t setting_globals[2][SETTING_GLOBALS]; // one for each version
static const char *setting_texts[2][PRVM_PROG_MAX][SETTING_TEXTS];

// Which programs are loaded, whether there is a server, and whether it is quiet.
void oracle_setting_state(int version, unsigned int loaded, qbool active, int quiet, int verbose)
{
	static const char *names[PRVM_PROG_MAX] = {"server", "client", "menu"};
	static mdef_t defs[] =
	{
		{ev_void, 0}, {ev_float, 1}, {ev_vector, 2}, {ev_string, 5}, {ev_float | DEF_SAVEGLOBAL, 6},
		{ev_vector | DEF_SAVEGLOBAL, 7}, {ev_string | DEF_SAVEGLOBAL, 10}, {ev_entity, 11},
	};
	static unsigned char flags[SETTING_TEXTS];
	int i;

	memset(flags, KNOWNSTRINGFLAG_ENGINE, sizeof(flags));
	for (i = 0;i < PRVM_PROG_MAX;i++)
	{
		prvm_prog_list[i].knownstrings = setting_texts[version][i];
		prvm_prog_list[i].knownstrings_flags = flags;
		prvm_prog_list[i].numknownstrings = SETTING_TEXTS;
		prvm_prog_list[i].loaded = loaded >> i & 1;
		prvm_prog_list[i].name = names[i];
		prvm_prog_list[i].globaldefs = defs;
		prvm_prog_list[i].globals.fp = setting_globals[version];
	}
	sv.active = active;
	sv_disablenotify.integer = quiet;
	resizes = true;
	developer_extra.integer = verbose;
}

cvar_t *oracle_new_setting(unsigned int flags, const char *name, const char *string)
{
	cvar_t *setting = calloc(1, sizeof(*setting));

	if (!setting)
		abort();
	setting->flags = flags;
	setting->name = strdup(name);
	setting->string = strdup(string);
	setting->description = "of the engine";
	return setting;
}

void oracle_use_setting(cvar_t *setting, int program, int definition, int text)
{
	setting->globaldefindex[program] = definition;
	setting->globaldefindex_stringno[program] = PRVM_KNOWNSTRINGBASE + text % SETTING_TEXTS;
}

// A source of commands with these words.
cmd_state_t *oracle_setting_command(cvar_state_t *cvars, unsigned int flags, int argc, const char *const *argv)
{
	static cmd_state_t command;
	int i;

	command.null_string = "";
	command.cvars = cvars;
	command.cvars_flagsmask = flags;
	command.argc = argc;
	for (i = 0;i < argc;i++)
		command.argv[i] = argv[i];
	return &command;
}

void oracle_local_settings(unsigned int flags)
{
	cmd_local->cvars_flagsmask = flags;
}

// Prints the list, and with links also the table.
void oracle_print_settings(const cvar_state_t *cvars, int version, qbool links)
{
	const cvar_t *var;
	const cvar_hash_t *hash;
	int i;

	for (var = cvars->vars;var;var = var->next)
	{
		Con_Printf("%s: %x \"%s\" \"%s\" %i %a [%s] \"%s\" %i", var->name, var->flags, var->string, var->defstring,
			var->integer, var->value, var->description, var->initstring ? var->initstring : "none", var->aliases_size);
		for (i = 0;i < var->aliases_size;i++)
			Con_Printf(" %s", var->aliases[i]);
		if (var->aliases && var->aliases[i])
			Con_Printf(" no end");
		for (i = 0;i < PRVM_PROG_MAX;i++)
		{
			int text = var->globaldefindex[i] < 0 || !var->globaldefindex_stringno[i] ? -1 : var->globaldefindex_stringno[i] - PRVM_KNOWNSTRINGBASE;

			Con_Printf(" %i:%i%s", var->globaldefindex[i], text, text >= 0 && setting_texts[version][i][text] == var->string ? " known" : "");
		}
		Con_Printf("%s\n", var->callback ? " calls" : "");
	}
	// Later, something else can have the address of a text that is gone.
	memset(setting_texts[version], 0, sizeof(setting_texts[version]));
	for (i = 0;i < SETTING_GLOBALS;i++)
		Con_Printf("%x ", ((const unsigned int *)setting_globals[version])[i]);
	for (i = 0;links && i < CVAR_HASHSIZE;i++)
		for (hash = cvars->hashtable[i];hash;hash = hash->next)
			Con_Printf("\n%i %s", i, hash->cvar->name);
	Con_Printf("\n");
}

void oracle_forget_settings(cvar_state_t *cvars, int version)
{
	memset(cvars, 0, sizeof(*cvars));
	memset(setting_globals[version], 0, sizeof(setting_globals[version]));
	memset(setting_texts[version], 0, sizeof(setting_texts[version]));
}

void oracle_print_setting(const cvar_t *setting)
{
	Con_Printf("changed %s to \"%s\" %i\n", setting->name, setting->string, setting->integer);
}

size_t oracle_setting_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(cvar_t), offsetof(cvar_t, name), offsetof(cvar_t, string), offsetof(cvar_t, description),
		offsetof(cvar_t, integer), offsetof(cvar_t, value), offsetof(cvar_t, defstring), offsetof(cvar_t, callback),
		offsetof(cvar_t, aliases), offsetof(cvar_t, aliases_size), offsetof(cvar_t, initstring),
		offsetof(cvar_t, globaldefindex), offsetof(cvar_t, globaldefindex_stringno), offsetof(cvar_t, next),
		sizeof(cvar_state_t), offsetof(cvar_state_t, hashtable), sizeof(cvar_hash_t), offsetof(cvar_hash_t, next),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For prvm_exec.c and the functions for texts of prvm_edict.c

extern cvar_t prvm_coverage, prvm_statementprofiling, prvm_timeprofiling, prvm_traceqc;
extern cvar_t prvm_garbagecollection_enable, prvm_gameplayfix_div0is0, prvm_errordump;
extern qbool prvm_runawaycheck;
static jmp_buf program_frame;

size_t oracle_program_layout(size_t *out)
{
#define P(field) offsetof(prvm_prog_t, field)
	const size_t layout[] =
	{
		sizeof(prvm_prog_t), P(profiletime), P(functions), P(functions_covered), P(strings), P(stringssize),
		P(statements), P(entityfields), P(entityfieldsarea), P(numstatements), P(numfunctions), P(numglobals),
		P(statement_linenums), P(statement_columnnums), P(statement_profile), P(statements_covered),
		P(explicit_covered), P(numexplicitcoveragestatements), P(globals), P(builtins), P(numbuiltins), P(argc),
		P(trace), P(break_statement), P(break_stack_index), P(watch_global), P(watch_global_type),
		P(watch_global_value), P(watch_edict), P(watch_field), P(watch_field_type), P(watch_edictfield_value),
		P(xfunction), P(xstatement), P(stack), P(depth), P(localstack), P(localstack_used), P(tempstringsbuf),
		P(max_edicts), P(edicts), P(edictsfields), P(fieldoffsets), P(globaloffsets), P(funcoffsets),
		P(allowworldwrites), P(name), P(flag), P(loaded), P(statestring), P(error_cmd), P(ExecuteProgram),
		sizeof(mstatement_t), offsetof(mstatement_t, operand),
		sizeof(mfunction_t), offsetof(mfunction_t, parm_start), offsetof(mfunction_t, locals),
		offsetof(mfunction_t, tprofile), offsetof(mfunction_t, tbprofile), offsetof(mfunction_t, profile),
		offsetof(mfunction_t, builtinsprofile), offsetof(mfunction_t, callcount), offsetof(mfunction_t, totaltime),
		offsetof(mfunction_t, tprofile_total), offsetof(mfunction_t, profile_total),
		offsetof(mfunction_t, builtinsprofile_total), offsetof(mfunction_t, recursion), offsetof(mfunction_t, s_name),
		offsetof(mfunction_t, s_file), offsetof(mfunction_t, numparms), offsetof(mfunction_t, parm_size),
		sizeof(prvm_stack_t), offsetof(prvm_stack_t, f), offsetof(prvm_stack_t, tprofile_acc),
		offsetof(prvm_stack_t, profile_acc), offsetof(prvm_stack_t, builtinsprofile_acc),
		offsetof(sizebuf_t, maxsize), offsetof(sizebuf_t, cursize),
		offsetof(prvm_prog_fieldoffsets_t, nextthink), offsetof(prvm_prog_fieldoffsets_t, frame),
		offsetof(prvm_prog_fieldoffsets_t, think), offsetof(prvm_prog_globaloffsets_t, self),
		offsetof(prvm_prog_globaloffsets_t, time), offsetof(prvm_prog_funcoffsets_t, SV_Shutdown),
		offsetof(prvm_prog_funcoffsets_t, CSQC_Shutdown),
	};
#undef P

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

static void program_error(const char *format, ...)
{
	va_list args;

	va_start(args, format);
	vsnprintf(error_text, sizeof(error_text), format, args);
	va_end(args);
	Con_Printf("error: %s\n", error_text);
	longjmp(program_frame, 1);
}

// An empty program with this name.
static prvm_prog_t *fresh_program(prvm_prog_t *prog, int number)
{
	static const char *names[PRVM_PROG_MAX] = {"server", "client", "menu"};

	memset(prog, 0, sizeof(*prog));
	prog->name = names[number];
	prog->error_cmd = program_error;
	prog->loaded = true;
	return prog;
}

prvm_prog_t *oracle_fresh_program(int number)
{
	return fresh_program(prvm_prog_list + number, number);
}

// Whether there was an error.
qbool oracle_run_program(void (*execute)(prvm_prog_t *, func_t, const char *), prvm_prog_t *prog, func_t function, const char *message)
{
	if (setjmp(program_frame))
		return true;
	execute(prog, function, message);
	return false;
}

void oracle_program_settings(const int *values)
{
	prvm_coverage.integer = values[0];
	prvm_statementprofiling.integer = values[1];
	prvm_timeprofiling.integer = values[2];
	prvm_traceqc.integer = values[3];
	prvm_garbagecollection_enable.integer = values[4];
	prvm_gameplayfix_div0is0.integer = values[5];
	developer_insane.integer = values[6];
	prvm_runawaycheck = values[7];
	report.seed = 1;
	report.now = 0;
	clock_changes = values[2];
}

#include "prvm_cmds.h"

size_t oracle_text_layout(size_t *out)
{
#define P(field) offsetof(prvm_prog_t, field)
	size_t layout[] =
	{
		P(maxknownstrings), P(numknownstrings), P(firstfreeknownstring), P(knownstrings), P(knownstrings_flags),
		P(knownstrings_origin), P(stringbuffersarray), P(tempstringsbuf), P(leaktest_active), P(progs_mempool),
		PRVM_KNOWNSTRINGBASE, KNOWNSTRINGFLAG_ENGINE, KNOWNSTRINGFLAG_GCMARK, KNOWNSTRINGFLAG_GCPRUNE, VM_TEMPSTRING_MAXSIZE,
	};
#undef P

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

void oracle_text_settings(qbool debug, qbool insane)
{
	prvm_stringdebug.integer = c_prvm_stringdebug.integer = debug;
	developer_insane.integer = insane;
}

const char *PRVM_AllocationOrigin(prvm_prog_t *prog)
{
	char *origin;

	if (!prog->depth)
		return NULL;
	origin = (char *)Mem_Alloc(prog->progs_mempool, 32);
	dpsnprintf(origin, 32, "from %i", prog->xstatement);
	return origin;
}

void VM_Warning(prvm_prog_t *prog, const char *format, ...)
{
	char text[1024];
	va_list args;

	va_start(args, format);
	vsnprintf(text, sizeof(text), format, args);
	va_end(args);
	if (prog->statestring)
		Con_Printf("(%s) ", prog->statestring);
	Con_Printf("%s at %i: %s", prog->name, prog->xstatement, text);
}

mdef_t *PRVM_ED_FieldAtOfs(prvm_prog_t *prog, unsigned int ofs)
{
	static mdef_t field;

	field.s_name = ofs % 5;
	return &field;
}

void PRVM_ED_Print(prvm_prog_t *prog, prvm_edict_t *ed, const char *wildcard_fieldname)
{
	Con_Printf("entity %i %s\n", (int)(ed - prog->edicts), wildcard_fieldname ? wildcard_fieldname : "all");
}

mfunction_t *PRVM_ED_FindFunction(prvm_prog_t *prog, const char *name)
{
	int i;

	for (i = 0;i < prog->numfunctions;i++)
		if (!strcmp(PRVM_GetString(prog, prog->functions[i].s_name), name))
			return prog->functions + i;
	return NULL;
}

prvm_prog_t *PRVM_FriendlyProgFromString(const char *str)
{
	int i;

	for (i = 0;i < PRVM_PROG_MAX;i++)
		if (prvm_prog_list[i].name && !strcmp(prvm_prog_list[i].name, str))
			return prvm_prog_list + i;
	Con_Printf("no program %s\n", str);
	return NULL;
}

char *PRVM_GlobalString(prvm_prog_t *prog, int ofs, char *line, size_t linelength)
{
	dpsnprintf(line, linelength, "%i(%x)", ofs, prog->globals.ip[ofs]);
	return line;
}

void PRVM_Breakpoint(prvm_prog_t *prog, int stack_index, const char *text)
{
	Con_Printf("%s at %i, %i\n", text, prog->xstatement, stack_index);
}

void PRVM_Watchpoint(prvm_prog_t *prog, int stack_index, const char *text, etype_t type, prvm_eval_t *o, prvm_eval_t *n)
{
	size_t size = sizeof(prvm_vec_t) * (type == ev_vector ? 3 : 1);

	if (memcmp(o, n, size))
	{
		Con_Printf("%x became %x: ", o->_int, n->_int);
		PRVM_Breakpoint(prog, stack_index, text);
		memcpy(o, n, size);
	}
}

void PRVM_Prog_Reset(prvm_prog_t *prog)
{
	Con_Printf("reset %s\n", prog->name);
	prog->loaded = false;
}

void SV_FlushBroadcastMessages(void)
{
	Con_Printf("flush\n");
}

// For csprogs.c: a program without instructions. Its functions are made up here, and like most
// functions of the engine they print what they get, and change what they may change.

#include "cl_collision.h"
#include "clvm_cmds.h"
#include "prvm_cmds.h"
#include "sbar.h"

cvar_t csqc_progname = {CF_CLIENT, "csqc_progname", "game.dat", ""};
cvar_t csqc_progcrc = {CF_CLIENT, "csqc_progcrc", "", ""};
cvar_t csqc_progsize = {CF_CLIENT, "csqc_progsize", "", ""};
cvar_t csqc_usedemoprogs, csqc_lowres, cl_deathscoreboard, cl_noplayershadow, r_fullbright, vid_conheight;
r_refdef_view_t csqc_original_r_refdef_view, csqc_main_r_refdef_view;
qbool sb_showscores;
prvm_builtin_t vm_cl_builtins[3];
const int vm_cl_numbuiltins = 3;
const char *vm_sv_extensions[] = {"DP_ONE", "DP_TWO", NULL};
const char *vm_m_extensions[] = {"DP_MENU", NULL};

#define SHARED_ENTITIES 12
#define SHARED_FIELDS ((int)(sizeof(prvm_prog_fieldoffsets_t) / sizeof(int)) * 3)
#define SHARED_GLOBALS ((int)(sizeof(prvm_prog_globaloffsets_t) / sizeof(int)) * 3 + 40)
#define SHARED_MODELS 4
#define SHARED_TEXT 512

typedef struct sharedinfo_s
{
	unsigned int seed;
	int patience; // after how many calls the frame is abandoned, or 0 for never
	qbool quiet, loaded, loads, world, showscores, onground, inwater, demoplayback, demorecording, players;
	int functions[16];
	double time, realtime;
	int playerentity, viewentity, realplayerentity, maxclients, gametype, islocalgame, intermission, health, protocol, key_dest;
	int numentities, maxentities, numtempentities;
	int usedemoprogs, lowres, conwidth, conheight, deathscoreboard, noplayershadow, fullbright;
	int width, height, progcrc, progsize;
	unsigned int servermovesequence, sequence;
	int buttons;
	int text_length;
	int missing; // bits for fields that the program doesn't have: nextthink, frame, think
	int recorded_size, recorded_crc;
	const unsigned char *caught; // from a demo
	int caught_size;
	const char *functionnames; // with line breaks
	const float *globals, *fields;
	const qbool *free;
	unsigned char *message;
	int message_size;
}
sharedinfo_t;

typedef struct sharedwatch_s
{
	const char *name;
	const void *data;
	size_t size;
	void *before;
}
sharedwatch_t;

static struct
{
	sharedinfo_t info;
	unsigned int random;
	int patience;
	qbool active;
	int commands;
	prvm_edict_t edicts[SHARED_ENTITIES];
	edict_engineprivate_t priv[SHARED_ENTITIES];
	float globals[2048], fields[SHARED_ENTITIES * 1024];
	entity_render_t drawn[SHARED_ENTITIES + 1], temporary[4];
	entity_render_t *list[8];
	scoreboard_t scores[4];
	model_t models[SHARED_MODELS];
	mfunction_t functions[4];
	char strings[256];
	const char *known[64]; // texts of the engine, more need an allocation
	unsigned char knownflags[64];
	int texts; // how many of them were printed
	unsigned char temporarytexts[1 << 17];
	sharedwatch_t watches[24];
	int numwatches;
}
shared;

static unsigned int shared_random(unsigned int below)
{
	shared.random = shared.random * 1103515245 + 12345;
	return (shared.random >> 12) % below;
}

static float shared_float(void)
{
	static const float some[] = {0, 1, -1, 0.5f, 100, -0.0f, 1e9f, 3};

	return shared_random(3) ? ((int)shared_random(20001) - 10000) / 64.0f : some[shared_random(8)];
}

// Notes a call. Returns whether to do more than what is needed. The function can be one of those
// that never raise an error, which has a format that starts with a space.
static qbool shared_call(const char *format, ...)
{
	va_list args;
	char text[2048];

	if (shared.info.quiet)
		return false;
	va_start(args, format);
	vsnprintf(text, sizeof(text), format, args);
	va_end(args);
	Con_Printf("%s\n", text);
	if (shared.patience && *format != ' ' && !--shared.patience)
		Host_Error("abandoned");
	return true;
}

static unsigned int shared_hash(const void *data, size_t size)
{
	unsigned int hash = 5381;
	size_t i;

	if (shared.info.quiet)
		return 0;
	for (i = 0;i < size;i++)
		hash = hash * 33 + ((const unsigned char *)data)[i];
	return hash;
}

static void shared_command(void)
{
	if (!shared.active)
		return;
	shared_call("flags %x %x", csqc_progcrc.flags, csqc_progsize.flags);
	csqc_progcrc.flags |= shared.commands ? 0 : CF_READONLY;
}

static int shared_number(const prvm_edict_t *ed)
{
	return ed - shared.edicts;
}

static int shared_place(const entity_render_t *ent)
{
	return ent >= shared.temporary && ent < shared.temporary + 4 ? 100 + (int)(ent - shared.temporary) : (int)(ent - shared.drawn);
}

static int shared_model(const model_t *model)
{
	return model ? model - shared.models : -1;
}

// What the program does when one of its functions is called.
static void shared_execute(prvm_prog_t *prog, func_t fnum, const char *errormessage)
{
	static const int returned[] = {0, 1, 0, 3, 7, SHARED_ENTITIES - 1, 40000};
	int i;

	// The engine may only have a text during this call.
	for (;shared.texts < prog->numknownstrings;shared.texts++)
		if (!shared.info.quiet)
			Con_Printf("text %s\n", prog->knownstrings[shared.texts]);
	if (!shared_call("function %u, %s, time %a, self %x, %08x", fnum, errormessage, PRVM_clientglobalfloat(time), PRVM_clientglobaledict(self),
		shared_hash(shared.globals, sizeof(shared.globals))))
		return;
	for (i = 1;i < 28;i++)
		Con_Printf("%x ", prog->globals.ip[i]);
	Con_Printf("| %i %i, %i lights %i, %i%i, %08x %08x %08x\n", cl_message.readcount, cl_message.badread, r_refdef.scene.numentities, r_refdef.scene.numlights,
		prog->polygonbegin_guess2d, prog->tempstringsbuf.cursize, shared_hash(&r_refdef.view, sizeof(r_refdef.view)),
		shared_hash(&csqc_original_r_refdef_view, sizeof(r_refdef_view_t)), shared_hash(&csqc_main_r_refdef_view, sizeof(r_refdef_view_t)));
	for (i = 0;i < 8;i++)
	{
		int text = prog->globals.ip[OFS_PARM0 + i * 3], place = text - prog->stringssize, length = prog->tempstringsbuf.cursize - place - 1;

		if (text >= prog->stringssize && length >= 0)
			Con_Printf("temporary %i %08x%s\n", length, shared_hash(prog->tempstringsbuf.data + place, length), prog->tempstringsbuf.data[place + length] ? " without end" : "");
	}
	if (!fnum)
		Host_Error("%s", errormessage);
	if (shared_random(4))
		prog->globals.ip[OFS_RETURN] = returned[shared_random(shared_random(10) ? 6 : 7)];
	else
		VectorSet(prog->globals.fp + OFS_RETURN, shared_float(), shared_float(), shared_float());
	for (i = shared_random(4);i > 0;i--)
		prog->globals.fp[40 + shared_random(SHARED_GLOBALS - 40)] = shared_float();
	if (!shared_random(4))
		VectorSet(PRVM_clientglobalvector(v_right), shared_float(), shared_float(), shared_float());
	if (!shared_random(4))
		VectorSet(PRVM_clientglobalvector(trace_endpos), shared_float(), shared_float(), shared_float());
	switch (shared_random(12))
	{
	case 0:
		cl.time += 0.125;
		break;
	case 1:
		csqc_main_r_refdef_view.origin[shared_random(3)] = shared_float();
		break;
	case 2:
		r_refdef.view.origin[shared_random(3)] = shared_float();
		break;
	case 3:
		cl.csqc_server2csqcentitynumber[shared_random(4)] = shared_random(SHARED_ENTITIES);
		break;
	case 4:
		cl.playerentity = shared_random(4);
		break;
	case 5:
		prog->tempstringsbuf.cursize += 8;
		break;
	case 6:
		sb_showscores = !sb_showscores;
		break;
	case 7:
		key_dest = shared_random(3);
		break;
	case 8:
		for (i = shared_random(4);i > 0;i--)
			MSG_ReadByte(&cl_message);
		break;
	case 9:
		cl.csqc_vidvars.drawcrosshair = !cl.csqc_vidvars.drawcrosshair;
		break;
	case 10:
		shared.fields[shared_random(SHARED_ENTITIES * SHARED_FIELDS)] = shared_float();
		break;
	}
}

void VM_ClearTraceGlobals(prvm_prog_t *prog)
{
	PRVM_clientglobalfloat(trace_networkentity) = 77;
	PRVM_clientglobalfloat(trace_fraction) = 0;
	shared_call("clear trace");
}

void VM_GenerateFrameGroupBlend(prvm_prog_t *prog, framegroupblend_t *framegroupblend, const prvm_edict_t *ed)
{
	int i;

	if (!shared_call("animations of %i to %i", shared_number(ed), (int)(framegroupblend - ed->priv.server->framegroupblend)))
		return;
	for (i = 0;i < MAX_FRAMEGROUPBLENDS;i++)
	{
		framegroupblend[i].frame = shared_random(10);
		framegroupblend[i].lerp = shared_float();
		framegroupblend[i].start = shared_float();
	}
}

void VM_FrameBlendFromFrameGroupBlend(frameblend_t *frameblend, const framegroupblend_t *framegroupblend, const model_t *model, double curtime)
{
	int i;

	if (!shared_call("frames of %08x with %i at %a", shared_hash(framegroupblend, sizeof(framegroupblend_t) * MAX_FRAMEGROUPBLENDS), shared_model(model), curtime))
		return;
	for (i = 0;i < MAX_FRAMEBLENDS;i++)
	{
		frameblend[i].subframe = shared_random(10);
		frameblend[i].lerp = shared_float();
	}
}

void VM_UpdateEdictSkeleton(prvm_prog_t *prog, prvm_edict_t *ed, const model_t *edmodel, const frameblend_t *frameblend)
{
	if (!shared_call("bones of %i with %i, %08x", shared_number(ed), shared_model(edmodel), shared_hash(frameblend, sizeof(*frameblend) * MAX_FRAMEBLENDS)))
		return;
	ed->priv.server->skeleton.model = edmodel;
	ed->priv.server->skeleton.relativetransforms = (matrix4x4_t *)(size_t)(shared_random(2) * 64);
}

void VM_RemoveEdictSkeleton(prvm_prog_t *prog, prvm_edict_t *ed)
{
	shared_call("no bones for %i, %08x", shared_number(ed), shared_hash(ed->fields.fp, SHARED_FIELDS * sizeof(float)));
	ed->priv.server->skeleton.relativetransforms = NULL;
}

int CL_GetTagMatrix(prvm_prog_t *prog, matrix4x4_t *out, prvm_edict_t *ent, int tagindex, prvm_vec_t *returnshadingorigin)
{
	int i;

	*out = identitymatrix;
	if (returnshadingorigin)
		VectorSet(returnshadingorigin, 1, 2, 3);
	if (!shared_call("place of %i, %i, %i", shared_number(ent), tagindex, !returnshadingorigin))
		return 0;
	for (i = 0;i < 12;i++)
		out->m[i / 4][i % 4] = shared_float();
	return shared_random(3) ? 0 : 3;
}

entity_render_t *CL_NewTempEntity(double shadertime)
{
	entity_render_t *render;

	shared_call("new, %a", shadertime);
	if (r_refdef.scene.numentities >= r_refdef.scene.maxentities || r_refdef.scene.numtempentities >= 4)
		return NULL;
	render = shared.temporary + r_refdef.scene.numtempentities++;
	memset(render, 0, sizeof(*render));
	r_refdef.scene.entities[r_refdef.scene.numentities++] = render;
	render->shadertime = shadertime;
	render->alpha = 1;
	VectorSet(render->colormod, 1, 1, 1);
	VectorSet(render->glowmod, 1, 1, 1);
	return render;
}

void CL_ExpandCSQCRenderEntities(int num)
{
	shared_call("space for %i", num);
}

void CL_SetEntityColormapColors(entity_render_t *ent, int colormap)
{
	if (!shared_call(" colors of %i: %i", shared_place(ent), colormap))
		return;
	ent->colormap_pantscolor[0] = colormap;
}

void CL_UpdateRenderEntity(entity_render_t *ent)
{
	int i;

	if (!shared_call(" update %i, flags %x, %08x", shared_place(ent), ent->flags, shared_hash(ent->framegroupblend, sizeof(ent->framegroupblend))))
		return;
	for (i = 0;i < 3;i++)
	{
		ent->mins[i] = shared_float();
		ent->maxs[i] = shared_float();
	}
	ent->frameblend[0].subframe = 99;
}

void CSQC_R_RecalcView(void)
{
	shared_call("recalculate for %08x, %08x", shared_hash(shared.globals, sizeof(shared.globals)), shared_hash(cl.csqc_vieworigin, sizeof(vec3_t) * 2));
}

void R_RenderView_UpdateViewVectors(void)
{
	shared_call("view vectors of %08x", shared_hash(&r_refdef.view, sizeof(r_refdef.view)));
}

void R_DecalSystem_Reset(decalsystem_t *decalsystem)
{
	shared_call("no decals for %i, %i", (int)((char *)decalsystem - (char *)shared.drawn) / (int)sizeof(entity_render_t), decalsystem->numdecals);
}

void SCR_CenterPrint(const char *str)
{
	shared_call("center: %s", str);
}

void Sbar_DeathmatchOverlay(void)
{
	shared_call("scores");
}

void Cmd_ClearCSQCCommands(cmd_state_t *cmd)
{
	shared_call("no commands %i", cmd == cmd_local);
}

void PRVM_GarbageCollection(prvm_prog_t *prog)
{
	shared_call("collect %s, %i", prog->name, r_refdef.scene.numentities);
}

prvm_edict_t *PRVM_ED_Alloc(prvm_prog_t *prog)
{
	int number = 1 + shared_random(SHARED_ENTITIES - 1);

	shared_call("allocate %i", number);
	return prog->edicts + number;
}

qbool PRVM_ConsoleCommand(prvm_prog_t *prog, const char *text, size_t textlen, int *func, qbool preserve_self, int curself, double ptime, const char *error_message)
{
	shared_call("command %s, %i, %i %i %i %a %s", text, (int)textlen, (int)(func - (int *)&prog->funcoffsets), preserve_self, curself, ptime, error_message);
	return shared_random(2);
}

void CLVM_init_cmd(prvm_prog_t *prog)
{
	shared_call("start");
}

void CLVM_reset_cmd(prvm_prog_t *prog)
{
	shared_call("stop");
}

// Space for texts.
static void shared_space(prvm_prog_t *prog)
{
	prog->tempstringsbuf.data = shared.temporarytexts;
	prog->tempstringsbuf.maxsize = sizeof(shared.temporarytexts);
	prog->tempstringsbuf.cursize = 5;
	memset(shared.temporarytexts, 0, sizeof(shared.temporarytexts));
	prog->knownstrings = shared.known;
	prog->knownstrings_flags = shared.knownflags;
	prog->maxknownstrings = 64;
	prog->progs_mempool = (mempool_t *)&pools[1];
}

// The offsets of the program: each field and global variable has space for a vector.
static void shared_offsets(prvm_prog_t *prog)
{
	int i;

	for (i = 0;i < (int)(sizeof(prog->fieldoffsets) / sizeof(int));i++)
		((int *)&prog->fieldoffsets)[i] = i * 3;
	for (i = 0;i < (int)(sizeof(prog->globaloffsets) / sizeof(int));i++)
		((int *)&prog->globaloffsets)[i] = 40 + i * 3;
	memset(&prog->funcoffsets, 0, sizeof(prog->funcoffsets));
	memcpy(&prog->funcoffsets, shared.info.functions, sizeof(shared.info.functions));
	if (shared.info.missing & 1)
		prog->fieldoffsets.nextthink = -1;
	if (shared.info.missing & 2)
		prog->fieldoffsets.frame = -1;
	if (shared.info.missing & 4)
		prog->fieldoffsets.think = -1;
	prog->globals.fp = shared.globals;
	prog->edicts = shared.edicts;
	prog->num_edicts = SHARED_ENTITIES;
	prog->max_edicts = SHARED_ENTITIES;
	prog->entityfields = SHARED_FIELDS;
	prog->numglobals = SHARED_GLOBALS;
}

void PRVM_Prog_Init(prvm_prog_t *prog, cmd_state_t *cmd)
{
	shared_call("initialize, %i", cmd == cmd_local);
	memset(prog, 0, sizeof(*prog));
	shared_space(prog);
	shared.texts = 0;
}

static void shared_required(const prvm_required_field_t *fields, int count)
{
	int i;

	Con_Printf("%i:", count);
	for (i = 0;i < count;i++)
		Con_Printf(" %i %s", fields[i].type, fields[i].name);
	Con_Printf("\n");
}

void PRVM_Prog_Load(prvm_prog_t *prog, const char *filename, unsigned char *data, fs_offset_t size, void CheckRequiredFuncs(prvm_prog_t *prog, const char *filename),
	int numrequiredfields, prvm_required_field_t *required_field, int numrequiredglobals, prvm_required_field_t *required_global)
{
	const char *name = shared.info.functionnames;
	size_t length, used = 1;

	shared_call("load %s %i %08x, %s, pool %i, %i %i %i %i %i %i %i %i", filename, (int)size, shared_hash(data, size), prog->name,
		prog->progs_mempool == (mempool_t *)&pools[1], prog->num_edicts, prog->max_edicts, prog->limit_edicts, prog->reserved_edicts, prog->edictprivate_size,
		prog->extensionstring == vm_sv_extensions, prog->builtins == vm_cl_builtins, prog->numbuiltins);
	shared_required(required_field, numrequiredfields);
	shared_required(required_global, numrequiredglobals);
	Con_Printf("%i %i %i %i\n", prog->init_cmd == CLVM_init_cmd, prog->reset_cmd == CLVM_reset_cmd, prog->error_cmd == Host_Error, prog->load_edict(prog, shared.edicts));
	shared.functions[0].s_name = 0;
	for (prog->numfunctions = 1;*name;name += length)
	{
		length = strcspn(name, "\n");
		memcpy(shared.strings + used, name, length);
		shared.functions[prog->numfunctions++].s_name = used;
		used += length;
		shared.strings[used++] = 0;
		length += name[length] == '\n';
	}
	prog->functions = shared.functions;
	prog->strings = shared.strings;
	prog->stringssize = used;
	CheckRequiredFuncs(prog, filename);
	shared_offsets(prog);
	prog->loaded = shared.info.loads;
	prog->ExecuteProgram = shared_execute;
}

static void shared_watch(const char *name, const void *data, size_t size)
{
	sharedwatch_t *watch = shared.watches + shared.numwatches++;

	if (!watch->before)
		watch->before = malloc(size);
	watch->name = name;
	watch->data = data;
	watch->size = size;
	memcpy(watch->before, data, size);
}

// Prepares a client with a program.
void oracle_shared_client(const sharedinfo_t *info)
{
	static qbool known;
	prvm_prog_t *prog = CLVM_prog;
	float *place;
	int i;

	shared.info = *info;
	shared.random = info->seed;
	shared.patience = info->patience;
	shared.active = true;
	shared.texts = 0;
	shared.commands = info->seed & 1;
	shared.numwatches = 0;
	written.size = 0;

	memset(prog, 0, offsetof(prvm_prog_t, stack));
	memset(&prog->depth, 0, sizeof(*prog) - offsetof(prvm_prog_t, depth));
	prog->name = "client";
	prog->error_cmd = Host_Error;
	prog->ExecuteProgram = shared_execute;
	prog->loaded = info->loaded;
	prog->polygonbegin_guess2d = true;
	shared_space(prog);
	prog->flag = 8;
	prog->entityfields = SHARED_FIELDS;
	shared_offsets(prog);
	memcpy(shared.globals, info->globals, SHARED_GLOBALS * sizeof(float));
	memcpy(shared.fields, info->fields, SHARED_FIELDS * SHARED_ENTITIES * sizeof(float));
	memset(shared.priv, 0, sizeof(shared.priv));
	for (i = 0;i < SHARED_ENTITIES;i++)
	{
		shared.edicts[i].free = info->free[i];
		shared.edicts[i].priv.server = shared.priv + i;
		shared.edicts[i].priv.server->move = true;
		shared.edicts[i].fields.fp = shared.fields + i * SHARED_FIELDS;
	}

	for (i = 0;i <= SHARED_ENTITIES;i++)
	{
		memset(shared.drawn + i, 0, sizeof(entity_render_t));
		shared.drawn[i].flags = 0x7fffffff;
		shared.drawn[i].effects = 0x1000;
		shared.drawn[i].shadertime = 5;
		shared.drawn[i].transparent_offset = 6;
		shared.drawn[i].decalsystem.numdecals = i;
		VectorSet(shared.drawn[i].custommodellight_ambient, 1, 2, i);
	}
	memset(shared.temporary, 0, sizeof(shared.temporary));
	cl.csqcrenderentities = shared.drawn;
	r_refdef.scene.entities = shared.list;
	memset(shared.list, 0, sizeof(shared.list));
	r_refdef.scene.numentities = info->numentities;
	r_refdef.scene.maxentities = info->maxentities;
	r_refdef.scene.numtempentities = info->numtempentities;
	r_refdef.scene.numlights = 3;

	for (i = 0;i < SHARED_MODELS;i++)
	{
		model_t *model = shared.models + i;

		dpsnprintf(model->name, sizeof(model->name), "model%i", i);
		model->effects = i == 1 ? EF_FULLBRIGHT : i == 2 ? EF_DOUBLESIDED | EF_ROCKET : 0;
		model->soundfromcenter = i & 1;
		VectorSet(model->normalmins, -i, -20, -30.7f);
		VectorSet(model->normalmaxs, 1 + i, 27, 300.1f);
		cl.model_precache[i + 1] = model;
		cl.csqc_model_precache[i] = model;
	}
	cl.worldmodel = shared.models;

	cl.time = info->time;
	host.realtime = info->realtime;
	cl.playerentity = info->playerentity;
	cl.viewentity = info->viewentity;
	cl.realplayerentity = info->realplayerentity;
	cl.maxclients = info->maxclients;
	cl.gametype = info->gametype;
	cl.islocalgame = info->islocalgame;
	cl.intermission = info->intermission;
	cl.stats[STAT_HEALTH] = info->health;
	cls.protocol = info->protocol;
	key_dest = info->key_dest;
	sb_showscores = info->showscores;
	cl.onground = info->onground;
	cl.inwater = info->inwater;
	cl.csqc_vidvars.drawcrosshair = cl.csqc_vidvars.drawenginesbar = true;
	cls.servermovesequence = info->servermovesequence;
	cl.movecmd[0].sequence = info->sequence;
	cl.movecmd[0].buttons = info->buttons;
	cl.movecmd[0].forwardmove = shared_float();
	cl.movecmd[0].sidemove = shared_float();
	cl.movecmd[0].upmove = shared_float();
	for (i = 0;i < 3;i++)
	{
		cl.viewangles[i] = shared_float();
		cl.punchangle[i] = shared_float();
		cl.punchvector[i] = shared_float();
		cl.movement_velocity[i] = shared_float();
		cl.csqc_vieworigin[i] = cl.csqc_viewangles[i] = 0;
		cl.csqc_vieworiginfromengine[i] = shared_float();
		cl.csqc_viewanglesfromengine[i] = shared_float();
	}
	free(cl.entities);
	cl.entities = calloc(8, sizeof(entity_t));
	cl.max_entities = cl.num_entities = 8;
	for (i = 0;i < 4;i++)
		VectorSet(shared.scores[i].name, 'x', 0, 0);
	for (i = 0;i < 4;i++)
		shared.scores[i].colors = i * 17 + 1;
	for (i = 0;i < 8;i++)
	{
		for (place = cl.entities[i].render.matrix.m[0];place < cl.entities[i].render.matrix.m[3];place++)
			*place = shared_float();
	}
	cl.scores = info->players ? shared.scores : NULL;
	memset(cl.csqc_server2csqcentitynumber, 0, sizeof(cl.csqc_server2csqcentitynumber));
	for (i = 0;i < 8;i++)
		cl.csqc_server2csqcentitynumber[i] = shared_random(2) ? shared_random(SHARED_ENTITIES) : 0;
	cl.csqc_server2csqcentitynumber[MAX_EDICTS - 1] = 2;

	for (place = (float *)&r_refdef.view;(size_t)((char *)place - (char *)&r_refdef.view) < sizeof(r_refdef.view);place++)
		*place = 1;
	csqc_original_r_refdef_view = csqc_main_r_refdef_view = r_refdef.view;
	r_refdef.view.origin[0] = shared_float();
	csqc_original_r_refdef_view.origin[0] = csqc_main_r_refdef_view.origin[1] = shared_float();

	oracle_change_value(&csqc_usedemoprogs, info->usedemoprogs);
	oracle_change_value(&csqc_lowres, info->lowres);
	oracle_change_value(&vid_conwidth, info->conwidth);
	oracle_change_value(&vid_conheight, info->conheight);
	vid_conwidth.integer++;
	oracle_change_value(&cl_deathscoreboard, info->deathscoreboard);
	oracle_change_value(&cl_noplayershadow, info->noplayershadow);
	oracle_change_value(&r_fullbright, info->fullbright);
	csqc_progname.string = "game.dat";
	csqc_progcrc.integer = info->progcrc;
	csqc_progsize.integer = info->progsize;
	csqc_progcrc.flags = CF_CLIENT | CF_READONLY;
	csqc_progsize.flags = CF_SERVER | CF_READONLY;
	vid.mode.width = info->width;
	vid.mode.height = info->height;

	memset(cl.csqc_printtextbuf, 0, sizeof(cl.csqc_printtextbuf));
	memset(cl.csqc_printtextbuf, 'a', info->text_length);
	cl.csqc_printtextbuf_len = info->text_length;
	dp_strlcpy(cl.worldbasename, "stormkeep", sizeof(cl.worldbasename));
	dp_strlcpy(cl.worldmessage, "A storm", sizeof(cl.worldmessage));
	for (i = 0;i < 4;i++)
		dpsnprintf(cl.sound_name[i], sizeof(cl.sound_name[i]), "sound%i.wav", i * 11);
	dpsnprintf(cl.sound_name[MAX_SOUNDS - 1], sizeof(cl.sound_name[0]), "last.wav");

	cls.demoplayback = info->demoplayback;
	cls.demorecording = info->demorecording;
	cls.demopaused = false;
	dp_strlcpy(cls.demoname, "recorded.dem", sizeof(cls.demoname));
	cls.demofile = NULL;
	cls.demo_lastcsprogssize = info->recorded_size;
	cls.demo_lastcsprogscrc = info->recorded_crc;
	cls.caughtcsprogsdata = NULL;
	if (info->caught)
	{
		cls.caughtcsprogsdata = malloc(info->caught_size);
		memcpy(cls.caughtcsprogsdata, info->caught, info->caught_size);
	}
	cls.caughtcsprogsdatasize = info->caught_size;

	memset(&cl_message, 0, sizeof(cl_message));
	cl_message.data = info->message;
	cl_message.maxsize = cl_message.cursize = info->message_size;

	VectorSet(cl.world.mins, -1024, -1000, -900);
	VectorSet(cl.world.maxs, 1024, 1000, 900);
	if (info->world || !known)
	{
		static const vec3_t worldmins = {-1024, -1000, -900}, worldmaxs = {1024, 1000, 900};

		sv_areagrid_mingridsize.value = 128;
		cl_areagrid_link_SOLID_NOT.integer = 1;
		World_SetSize(&cl.world, "shared", worldmins, worldmaxs, prog);
		known = true;
	}
	if (info->quiet)
		return;

	shared_watch("global", shared.globals, sizeof(shared.globals));
	shared_watch("field", shared.fields, SHARED_FIELDS * SHARED_ENTITIES * sizeof(float));
	shared_watch("private", shared.priv, sizeof(shared.priv));
	shared_watch("entity", shared.edicts, sizeof(shared.edicts));
	shared_watch("drawn", shared.drawn, sizeof(shared.drawn));
	shared_watch("temporary", shared.temporary, sizeof(shared.temporary));
	shared_watch("list", shared.list, sizeof(shared.list));
	shared_watch("scene", &r_refdef.scene.numentities, 2 * sizeof(int));
	shared_watch("lights", &r_refdef.scene.numlights, sizeof(int));
	shared_watch("view", &r_refdef.view, sizeof(r_refdef.view));
	shared_watch("original view", &csqc_original_r_refdef_view, sizeof(r_refdef_view_t));
	shared_watch("main view", &csqc_main_r_refdef_view, sizeof(r_refdef_view_t));
	shared_watch("start of the client", &cl, offsetof(client_state_t, csqc_model_precache));
	shared_watch("time", &cl.paused, offsetof(client_state_t, model_precache) - offsetof(client_state_t, paused));
	shared_watch("client", &cl.worldmessage, offsetof(client_state_t, isquakeentity) - offsetof(client_state_t, worldmessage));
	shared_watch("limits", &cl.playerstandmins, offsetof(client_state_t, csqc_server2csqcentitynumber) - offsetof(client_state_t, playerstandmins));
	shared_watch("numbers", cl.csqc_server2csqcentitynumber, offsetof(client_state_t, world) - offsetof(client_state_t, csqc_server2csqcentitynumber));
	shared_watch("connection", &cls, offsetof(client_static_t, rcon_trying));
	shared_watch("caught", &cls.caughtcsprogsdatasize, sizeof(cls.caughtcsprogsdatasize));
	shared_watch("message", &cl_message, sizeof(cl_message));
	shared_watch("program", prog, offsetof(prvm_prog_t, stack));
	shared_watch("rest of the program", &prog->polygonbegin_model, sizeof(*prog) - offsetof(prvm_prog_t, polygonbegin_model));
	if (info->world)
		shared_watch("world", &cl.world, sizeof(cl.world));
	if (info->demorecording)
		cls.demofile = FS_OpenRealFile(cls.demoname, "wb", false);
}

// Prints all that has changed. The functions of the versions are different, so only whether
// there are any.
void oracle_print_shared(void)
{
	prvm_prog_t *prog = CLVM_prog;
	const unsigned int *before, *after;
	size_t place;
	int i;

	Con_Printf("program %s %i%i%i%i%i%i%i%i%i\n", prog->name, !!prog->begin_increase_edicts, !!prog->end_increase_edicts, !!prog->init_edict, !!prog->free_edict,
		!!prog->count_edicts, !!prog->load_edict, !!prog->init_cmd, !!prog->reset_cmd, prog->ExecuteProgram == shared_execute);
	prog->name = NULL;
	prog->begin_increase_edicts = prog->end_increase_edicts = prog->count_edicts = prog->init_cmd = prog->reset_cmd = NULL;
	prog->init_edict = prog->free_edict = NULL;
	prog->load_edict = NULL;
	prog->ExecuteProgram = NULL;
	Con_Printf("caught %i, flags %x %x, demo %i %08x, showing %i, keys %i\n", cls.caughtcsprogsdata != NULL, csqc_progcrc.flags, csqc_progsize.flags, (int)written.size, shared_hash(written.data, written.size),
		sb_showscores, key_dest);
	if (cls.demofile)
		FS_Close(cls.demofile);
	cls.demofile = NULL;
	for (i = 0;i < shared.numwatches;i++)
	{
		const sharedwatch_t *watch = shared.watches + i;

		if (!memcmp(watch->before, watch->data, watch->size))
			continue;
		before = watch->before;
		after = watch->data;
		for (place = 0;place < watch->size / 4;place++)
			if (before[place] != after[place])
				Con_Printf("%s %i: %x\n", watch->name, (int)place, after[place]);
	}
	cls.demorecording = cls.demoplayback = false;
	shared.active = false;
}

// The entity of the program with this number.
prvm_edict_t *oracle_shared_entity(int number)
{
	return shared.edicts + number;
}

// Links all entities of the program that are in use, in the engine's way.
void oracle_link_shared(void)
{
	int i;

	for (i = 0;i < SHARED_ENTITIES;i++)
		if (!shared.edicts[i].free)
			CL_LinkEdict(shared.edicts + i);
	shared_watch("world", &cl.world, sizeof(cl.world));
}

// Calls one of the functions that a program gets from CL_VM_Init.
void oracle_call_hook(const prvm_prog_t *hooks, int hook, int entity)
{
	prvm_edict_t *ed = shared.edicts + entity;

	switch (hook)
	{
	case 0:
		hooks->begin_increase_edicts(CLVM_prog);
		break;
	case 1:
		hooks->end_increase_edicts(CLVM_prog);
		break;
	case 2:
		hooks->init_edict(CLVM_prog, ed);
		break;
	case 3:
		hooks->free_edict(CLVM_prog, ed);
		break;
	case 4:
		hooks->count_edicts(CLVM_prog);
		break;
	default:
		Con_Printf("%i\n", hooks->load_edict(CLVM_prog, ed));
		break;
	}
}

// Copies the functions that the program has got.
void oracle_keep_hooks(prvm_prog_t *hooks)
{
	*hooks = *CLVM_prog;
}

size_t oracle_csqc_layout(size_t *out)
{
#define D(field) offsetof(entity_render_t, field)
#define P(field) offsetof(prvm_prog_t, field)
#define F(field) offsetof(prvm_prog_fieldoffsets_t, field)
#define G(field) offsetof(prvm_prog_globaloffsets_t, field)
#define C(field) offsetof(prvm_prog_funcoffsets_t, field)
	const size_t layout[] =
	{
		sizeof(entity_render_t), D(matrix), D(inversematrix), D(alpha), D(scale), D(transparent_offset), D(model), D(entitynumber),
		D(effects), D(skinnum), D(flags), D(colormod), D(glowmod), D(framegroupblend), D(shadertime), D(mins), D(maxs), D(frameblend),
		D(skeleton), D(custommodellight_ambient), D(custommodellight_diffuse), D(custommodellight_lightdir), D(custommodellight_origin),
		D(allowdecals), D(decalsystem), D(userwavefunc_param),
		P(inittime), P(progs_mempool), P(polygonbegin_guess2d), P(num_edicts), P(limit_edicts), P(reserved_edicts), P(edictprivate_size),
		P(extensionstring), P(begin_increase_edicts), P(end_increase_edicts), P(init_edict), P(free_edict), P(count_edicts), P(load_edict),
		P(init_cmd), P(reset_cmd), sizeof(edict_engineprivate_t), offsetof(edict_engineprivate_t, move), offsetof(edict_engineprivate_t, framegroupblend),
		offsetof(model_t, effects),
		F(alpha), F(camera_transform), F(colormap), F(colormod), F(effects), F(entnum), F(glowmod), F(model), F(predraw), F(renderflags),
		F(scale), F(shadertime), F(skin), F(userwavefunc_param0), F(userwavefunc_param1), F(userwavefunc_param2), F(userwavefunc_param3),
		F(modellight_ambient), F(modellight_diffuse), F(modellight_dir),
		G(clientcommandframe), G(cltime), G(coop), G(deathmatch), G(dmg_origin), G(dmg_save), G(dmg_take), G(frametime), G(input_angles),
		G(input_buttons), G(input_movevalues), G(intermission), G(mapname), G(maxclients), G(player_localentnum), G(player_localnum),
		G(pmove_inwater), G(pmove_onground), G(pmove_org), G(pmove_vel), G(sb_showscores), G(servercommandframe), G(serverdeltatime),
		G(serverprevtime), G(servertime), G(trace_endpos), G(trace_networkentity), G(transparent_offset), G(v_forward), G(v_right), G(v_up),
		G(view_angles), G(view_punchangle), G(view_punchvector),
		C(CSQC_ConsoleCommand), C(CSQC_Ent_Remove), C(CSQC_Ent_Spawn), C(CSQC_Ent_Update), C(CSQC_Event_Sound), C(CSQC_Init), C(CSQC_InputEvent),
		C(CSQC_Parse_CenterPrint), C(CSQC_Parse_Print), C(CSQC_Parse_StuffCmd), C(CSQC_Parse_TempEntity), C(CSQC_Shutdown), C(CSQC_UpdateView),
		C(CSQC_DrawHud), C(CSQC_DrawScores),
		SHARED_FIELDS, SHARED_GLOBALS, SHARED_ENTITIES,
	};
#undef D
#undef P
#undef F
#undef G
#undef C

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

size_t oracle_csqc_constants(int *out)
{
	const int values[] =
	{
		RENDER_VIEWMODEL, RENDER_EXTERIORMODEL, RENDER_WORLDOBJECT, RENDER_CUSTOMIZEDMODELLIGHT, RENDER_SHADOW, RENDER_LIGHT, RENDER_NOSELFSHADOW,
		RENDER_NODEPTHTEST, RENDER_ADDITIVE, RENDER_DOUBLESIDED, RENDER_DYNAMICMODELLIGHT,
		EF_ADDITIVE, EF_FULLBRIGHT, EF_NOSHADOW, EF_NODEPTHTEST, EF_DOUBLESIDED, EF_NOSELFSHADOW, EF_DYNAMICMODELLIGHT,
		RF_VIEWMODEL, RF_EXTERNALMODEL, RF_DEPTHHACK, RF_ADDITIVE, RF_USETRANSPARENTOFFSET, RF_WORLDOBJECT, RF_FULLBRIGHT, RF_NOSHADOW,
		RF_MODELLIGHT, RF_DYNAMICMODELLIGHT, svc_stufftext, svc_downloaddata,
	};

	memcpy(out, values, sizeof(values));
	return sizeof(values) / sizeof(values[0]);
}

// For the loader of prvm_edict.c. Everything is here once for C and once for Rust. The settings
// that programs make are in a list of cvar.c, or of its replacement.

static struct
{
	cvar_state_t cvars[2];
	cmd_state_t console[2];
	int flag; // for programs that are checked
	qbool refuse;
}
loader;

// Forgets all settings that programs have made. Their memory isn't freed.
void oracle_loader_start(double now, float frametime)
{
	int i;

	memset(&loader, 0, sizeof(loader));
	memset(&cvars_all, 0, sizeof(cvars_all));
	for (i = 0;i < 2;i++)
	{
		loader.console[i].cvars = &loader.cvars[i];
		loader.console[i].cvars_flagsmask = CF_CLIENT | CF_SERVER;
	}
	host.realtime = now;
	sv.frametime = frametime;
	cl.realframetime = frametime * 2;
	resizes = true;
	report.seed = 1;
	report.now = 0;
	clock_changes = false;
}

cmd_state_t *oracle_loader_console(int version)
{
	return &loader.console[version];
}

cvar_state_t *oracle_loader_settings(int version)
{
	return &loader.cvars[version];
}

mempool_t *oracle_loader_pool(int version)
{
	return (mempool_t *)&program_pools[version];
}

// Prints everything of a program. Places in memory are only compared with others.
void oracle_print_program(const prvm_prog_t *prog)
{
	const int *numbers;
	int i, j;

	Con_Printf("times %g %g %g, loaded %i, flag %i, crc %i\n", prog->starttime, prog->inittime, prog->profiletime, prog->loaded, prog->flag, prog->filecrc);
	Con_Printf("in the file:");
	for (numbers = &prog->progs_version, i = 0;i < 9;i++)
		Con_Printf(" %i", numbers[i]);
	Con_Printf("\ncounts:");
	for (numbers = &prog->numstatements, i = 0;i < 6;i++)
		Con_Printf(" %i", numbers[i]);
	Con_Printf(" %i %i %i %i\ntexts:", prog->entityfields, prog->entityfieldsarea, prog->stringssize, prog->numexplicitcoveragestatements);
	for (i = 0;prog->strings && i < prog->stringssize;i++)
		Con_Printf("%02x", (unsigned char)prog->strings[i]);
	for (i = 0;prog->functions && i < prog->numfunctions;i++)
	{
		const mfunction_t *f = prog->functions + i;
		Con_Printf("\nfunction %i %i %i %i %i %i:", f->first_statement, f->parm_start, f->locals, f->s_name, f->s_file, f->numparms);
		for (j = 0;j < 8;j++)
			Con_Printf(" %i", f->parm_size[j]);
		Con_Printf(", %g %g %g %g %g %g %g %g %g %i", f->tprofile, f->tbprofile, f->profile, f->builtinsprofile, f->callcount, f->totaltime, f->tprofile_total, f->profile_total, f->builtinsprofile_total, f->recursion);
	}
	for (i = 0;prog->statements && i < prog->numstatements;i++)
		Con_Printf("\nstatement %i: %i %i %i, %g %g, %i %i", prog->statements[i].op, prog->statements[i].operand[0], prog->statements[i].operand[1], prog->statements[i].operand[2],
			prog->statement_profile[i], prog->explicit_profile[i], prog->statement_linenums ? prog->statement_linenums[i] : -1, prog->statement_columnnums ? prog->statement_columnnums[i] : -1);
	for (i = 0;prog->globaldefs && i < prog->numglobaldefs;i++)
		Con_Printf("\nglobal %x %u %i", prog->globaldefs[i].type, prog->globaldefs[i].ofs, prog->globaldefs[i].s_name);
	for (i = 0;prog->fielddefs && i < prog->numfielddefs;i++)
		Con_Printf("\nfield %x %u %i", prog->fielddefs[i].type, prog->fielddefs[i].ofs, prog->fielddefs[i].s_name);
	Con_Printf("\nvalues:");
	for (i = 0;prog->globals.ip && i < prog->numglobals;i++)
		Con_Printf(" %x", prog->globals.ip[i]);
	Con_Printf("\nknown: %i %i %i", prog->maxknownstrings, prog->numknownstrings, prog->firstfreeknownstring);
	for (i = 0;i < prog->numknownstrings;i++)
		Con_Printf("\n%i %s", prog->knownstrings_flags[i], prog->knownstrings[i] ? prog->knownstrings[i] : "-");
	Con_Printf("\nsearch: %i %i %i %i %i\nplaces:", prog->gc.stage, prog->gc.globals_mark_progress, prog->gc.fields_mark_progress, prog->gc.fields_mark_progress_entity, prog->gc.knownstrings_sweep_progress);
	numbers = (const int *)&prog->fieldoffsets;
	for (i = 0;i < (int)((sizeof(prog->fieldoffsets) + sizeof(prog->globaloffsets) + sizeof(prog->funcoffsets)) / sizeof(int));i++)
		Con_Printf(" %i", numbers[i]);
	Con_Printf("\nentities: %i %i %i %i %i\n", prog->num_edicts, prog->max_edicts, prog->limit_edicts, prog->reserved_edicts, prog->edictprivate_size);
	for (i = 0;prog->edicts && i < prog->max_edicts;i++)
	{
		const prvm_edict_t *ed = prog->edicts + i;
		if ((char *)ed->priv.required != (char *)prog->edictprivate + i * prog->edictprivate_size || ed->fields.fp != prog->edictsfields.fp + i * prog->entityfields)
			Con_Printf("entity %i is somewhere else\n", i);
		if (!ed->priv.required->mark && !ed->free && !ed->freetime)
			continue;
		Con_Printf("%i: %i %g %i\n", i, ed->free, ed->freetime, ed->priv.required->mark);
	}
	Con_Printf("others: %i %i %i %i %i %i %i %i, console %i, texts %i %i\n", prog->break_statement, prog->watch_global_type, prog->watch_field_type, prog->leaktest_active, prog->argc, prog->trace, prog->depth, prog->xstatement,
		prog->console_cmd != NULL, prog->tempstringsbuf.cursize, prog->tempstringsbuf.maxsize);
}

// Prints all settings of a version with the variables that they belong to.
void oracle_print_loader_settings(int version)
{
	const cvar_t *cvar;
	int i;

	for (cvar = loader.cvars[version].vars;cvar;cvar = cvar->next)
	{
		Con_Printf("%s = %s, %a", cvar->name, cvar->string, cvar->value);
		for (i = 0;i < 3;i++)
			Con_Printf(" %i", cvar->globaldefindex[i]);
		for (i = 0;i < 3;i++)
			Con_Printf(" %i", cvar->globaldefindex_stringno[i]);
		Con_Printf("\n");
	}
}

// Prints the settings of the virtual machine itself, and whether the engine knows them.
void oracle_print_machine_settings(int version)
{
#define S(cvar) extern cvar_t cvar, c_##cvar; {const cvar_t *v = version ? &cvar : &c_##cvar; Con_Printf("%s = %s, %g %i, flags %x, %i: %s\n", v->name, v->string, v->value, v->integer, v->flags, Cvar_FindVar(&cvars_all, v->name, ~0) == v, v->description);}
	S(prvm_language) S(prvm_traceqc) S(prvm_statementprofiling) S(prvm_timeprofiling) S(prvm_coverage)
	S(prvm_backtraceforwarnings) S(prvm_leaktest) S(prvm_leaktest_follow_targetname) S(prvm_leaktest_ignore_classnames)
	S(prvm_errordump) S(prvm_breakpointdump) S(prvm_reuseedicts_startuptime) S(prvm_reuseedicts_neverinsameframe)
	S(prvm_garbagecollection_enable) S(prvm_garbagecollection_notify) S(prvm_garbagecollection_scan_limit)
	S(prvm_garbagecollection_strings) S(prvm_stringdebug) S(sv_entfields_noescapes) S(prvm_gameplayfix_div0is0)
#undef S
}

void Host_LockSession(void)
{
	Con_Printf("lock session\n");
}

void Crypto_LoadKeys(void)
{
	Con_Printf("load keys\n");
}

// Checks a program, and refuses it if a test wants that.
void oracle_check_program(prvm_prog_t *prog, const char *filename)
{
	Con_Printf("check %s, %i %i\n", filename, prog->loaded, prog->flag);
	prog->flag |= loader.flag;
	if (loader.refuse)
		prog->error_cmd("%s is refused", filename);
}

void oracle_loader_check(int flag, qbool refuse)
{
	loader.flag = flag;
	loader.refuse = refuse;
}

void oracle_program_event(prvm_prog_t *prog)
{
	Con_Printf("event of %s: %i %i %i %i\n", prog->name, prog->loaded, prog->num_edicts, prog->max_edicts, prog->entityfieldsarea);
}

// Runs the 20 commands that were added last, without any words after their names.
void oracle_run_commands(void)
{
	int i;

	for (i = 19;i >= 0;i--)
	{
		Con_Printf("%s: ", known_commands[i].name);
		known_commands[i].function(oracle_setting_command(&cvars_all, CF_SERVER, 1, &known_commands[i].name));
	}
}

static unsigned int fill_seed;

static int fill_random(int count)
{
	fill_seed = fill_seed * 1664525 + 1013904223;
	return (int)((fill_seed >> 8) % (unsigned int)count);
}

// A number for a variable with a text. Only global variables can have one that never existed.
static int fill_text(prvm_prog_t *prog, qbool global)
{
	switch (fill_random(global ? 5 : 4))
	{
	case 0:
		return 0;
	case 1:
		return prog->stringssize ? fill_random(prog->stringssize) : 0;
	case 2:
	case 3:
		return prog->numknownstrings ? PRVM_KNOWNSTRINGBASE + fill_random(prog->numknownstrings) : 0;
	default:
		return PRVM_KNOWNSTRINGBASE + prog->numknownstrings + fill_random(9);
	}
}

// Gives a program texts and entities as if it had run for a while. Some of these are used, others
// are forgotten. If this is wild, a global variable can have an entity that doesn't exist.
void oracle_fill_program(prvm_prog_t *prog, unsigned int seed, qbool wild)
{
	static const char *classes[] = {"monster", "door", "light", "", "target"};
	int i, j, texts[24];
	char *text;

	fill_seed = seed;
	prog->depth = 1;
	for (i = 0;i < 24;i++)
	{
		prog->xstatement = i;
		prog->depth = fill_random(4) != 0;
		texts[i] = PRVM_AllocString(prog, 32, &text);
		dpsnprintf(text, 32, "%s", i < 5 ? classes[i] : "text");
	}
	for (i = 5;i < 24;i++)
	{
		if (!fill_random(4))
			PRVM_FreeString(prog, texts[i]);
		else if (fill_random(2))
			prog->knownstrings_flags[texts[i] - PRVM_KNOWNSTRINGBASE] = fill_random(2) ? KNOWNSTRINGFLAG_GCPRUNE : 0;
	}
	for (i = 0;i < prog->numglobaldefs;i++)
	{
		const mdef_t *d = prog->globaldefs + i;
		if ((d->type & ~DEF_SAVEGLOBAL) == ev_string)
			prog->globals.ip[d->ofs] = fill_text(prog, true);
		if ((d->type & ~DEF_SAVEGLOBAL) == ev_entity)
			prog->globals.ip[d->ofs] = fill_random(wild ? prog->max_edicts + 5 : prog->max_edicts) - (wild && !fill_random(6));
	}
	prog->num_edicts += fill_random(30); // min would do this twice
	prog->num_edicts = min(prog->max_edicts, prog->num_edicts);
	for (i = 0;i < prog->num_edicts;i++)
	{
		prvm_edict_t *ed = prog->edicts + i;
		ed->free = i > prog->reserved_edicts && !fill_random(5);
		ed->freetime = prog->inittime + fill_random(3) - 0.5;
		if (fill_random(4))
			ed->priv.required->allocation_origin = "somewhere";
		for (j = 0;j < prog->numfielddefs;j++)
		{
			const mdef_t *d = prog->fielddefs + j;
			int *value = ed->fields.ip + d->ofs;
			switch (d->type)
			{
			case ev_string:
				*value = fill_random(3) ? fill_text(prog, false) : texts[fill_random(5)];
				break;
			case ev_entity:
				*value = fill_random(3) ? 0 : fill_random(prog->num_edicts);
				break;
			case ev_float:
				ed->fields.fp[d->ofs] = fill_random(20) ? 0 : fill_random(5) - 2;
				break;
			case ev_function:
				*value = fill_random(3) == 0;
				break;
			}
		}
	}
	for (i = 0;i < 5;i++)
	{
		prvm_stringbuffer_t *list = (prvm_stringbuffer_t *)Mem_ExpandableArray_AllocRecord(&prog->stringbuffersarray);
		list->origin = fill_random(3) ? NULL : "a list";
	}
	if (!fill_random(3))
		Mem_ExpandableArray_FreeRecord(&prog->stringbuffersarray, Mem_ExpandableArray_RecordAtIndex(&prog->stringbuffersarray, 2));
	for (i = 0;i < 3;i++)
	{
		j = fill_random(PRVM_MAX_OPENFILES);
		prog->openfiles[j] = fill_random(2) ? (qfile_t *)prog : NULL;
		prog->openfiles_origin[j] = fill_random(3) ? "a file" : NULL;
		j = fill_random(PRVM_MAX_OPENSEARCHES);
		prog->opensearches[j] = fill_random(2) ? (fssearch_t *)prog : NULL;
		prog->opensearches_origin[j] = fill_random(3) ? "a search" : NULL;
	}
	if (fill_random(2))
		PRVM_SetTempString(prog, "temporary", 9);
}

// For the functions for entities of prvm_edict.c: a program without instructions. Its functions
// do random things with its entities.

cvar_t developer;
extern cvar_t prvm_breakpointdump, prvm_reuseedicts_startuptime, prvm_reuseedicts_neverinsameframe, sv_entfields_noescapes;
extern cvar_t c_prvm_breakpointdump, c_prvm_reuseedicts_startuptime, c_prvm_reuseedicts_neverinsameframe, c_sv_entfields_noescapes;
prvm_edict_t *c_PRVM_ED_Alloc(prvm_prog_t *prog);

// Also in lib.rs.
typedef struct entitygame_s
{
	char *strings;
	int stringssize;
	mdef_t *fields;
	int numfields;
	mdef_t *globals;
	int numglobals;
	mfunction_t *functions;
	int numfunctions;
	int fieldsize; // how many numbers the fields of an entity have
	int globalsize;
	int entities, space, limit, reserved;
	int classname, prefix; // where these are
	int known[4]; // the functions GameCommand, and those for each entity: none, after and before
	int depth;
	unsigned int seed;
	qbool leaks, errors, world;
	prvm_edict_t *(*make)(prvm_prog_t *);
	void (*remove)(prvm_prog_t *, prvm_edict_t *);
}
entitygame_t;

static struct
{
	unsigned int seed;
	qbool errors, quiet;
	prvm_edict_t *(*make)(prvm_prog_t *);
	void (*remove)(prvm_prog_t *, prvm_edict_t *);
	prvm_vec_t globals[64];
	cvar_state_t settings;
}
entitygame;

static unsigned int entitygame_random(unsigned int range)
{
	entitygame.seed = entitygame.seed * 1664525 + 1013904223;
	return (entitygame.seed >> 8) % range;
}

static void entitygame_prepare(prvm_prog_t *prog, prvm_edict_t *ed)
{
	if (entitygame.quiet)
		return;
	Con_Printf("prepare %i%s at %a\n", (int)(ed - prog->edicts), ed->free ? " free" : "", ed->freetime);
	if (prog->entityfields && !entitygame_random(4))
		ed->fields.ip[entitygame_random(prog->entityfields)] = 3;
}

static void entitygame_free(prvm_prog_t *prog, prvm_edict_t *ed)
{
	if (!entitygame.quiet)
		Con_Printf("free %i%s at %a\n", (int)(ed - prog->edicts), ed->free ? " free" : "", ed->freetime);
}

static void entitygame_count(prvm_prog_t *prog)
{
	Con_Printf("count %s\n", prog->name);
}

static qbool entitygame_wants(prvm_prog_t *prog, prvm_edict_t *ed)
{
	if (entitygame.quiet)
		return true;
	Con_Printf("wants %i\n", (int)(ed - prog->edicts));
	return entitygame_random(6);
}

static void entitygame_grow(prvm_prog_t *prog)
{
	if (!entitygame.quiet)
		Con_Printf("space for %i\n", prog->max_edicts);
}

static void entitygame_execute(prvm_prog_t *prog, func_t function, const char *message)
{
	int self = prog->globals.ip[prog->globaloffsets.self], text = prog->globals.ip[OFS_PARM0];
	unsigned int hash = 0;
	int i;

	if (entitygame.quiet)
		return;
	for (i = 0;i < prog->numglobals;i++)
		hash = hash * 31 + prog->globals.ip[i];
	Con_Printf("run %u \"%s\" for %i at %a, %08x, \"%s\" %i\n", function, message, self, prog->globals.fp[prog->globaloffsets.time], hash,
		text >= prog->stringssize ? PRVM_GetString(prog, text) : "", prog->tempstringsbuf.cursize);
	switch (entitygame_random(entitygame.errors ? 12 : 11))
	{
	case 0:
		if (self >= 0 && self < prog->max_edicts)
			entitygame.remove(prog, prog->edicts + self);
		break;
	case 1:
		entitygame.make(prog);
		break;
	case 2:
		entitygame.remove(prog, prog->edicts + entitygame_random(prog->num_edicts));
		break;
	case 3:
	case 4:
		if (self >= 0 && self < prog->max_edicts)
			prog->edicts[self].fields.ip[entitygame_random(prog->entityfields)] = entitygame_random(5);
		break;
	case 11:
		prog->error_cmd("the program has failed");
	}
}

prvm_prog_t *oracle_entity_game(int number, const entitygame_t *info)
{
	static mstatement_t statements[32];
	static double profile[32];
	prvm_prog_t *list = info->make == c_PRVM_ED_Alloc ? c_prvm_prog_list : prvm_prog_list;
	prvm_prog_t *prog = list + number;
	int i;

	resizes = true; // when there are more entities
	for (i = 0;i < PRVM_PROG_MAX;i++)
		if (list[i].end_increase_edicts == entitygame_grow)
		{
			free(list[i].edicts);
			Mem_Free(list[i].edictprivate);
			Mem_Free(list[i].edictsfields.fp);
		}
	for (i = 0;i < PRVM_PROG_MAX;i++)
		fresh_program(list + i, i)->loaded = i == number;
	entitygame.seed = info->seed;
	entitygame.errors = info->errors;
	entitygame.make = info->make;
	entitygame.remove = info->remove;
	entitygame.quiet = quiet_links = false;
	linking = prog;
	clear_temporary = true;
	prog->starttime = 1;
	prog->strings = info->strings;
	prog->stringssize = info->stringssize;
	prog->fielddefs = info->fields;
	prog->numfielddefs = info->numfields;
	prog->globaldefs = info->globals;
	prog->numglobaldefs = info->numglobals;
	prog->functions = info->functions;
	prog->numfunctions = prog->progs_numfunctions = info->numfunctions;
	for (i = 0;i < 32;i++)
		statements[i].operand[0] = statements[i].operand[1] = statements[i].operand[2] = -1;
	prog->statements = statements;
	prog->statement_profile = profile;
	prog->numstatements = 32;
	prog->entityfields = info->fieldsize;
	memset(entitygame.globals, 0, sizeof(entitygame.globals));
	prog->globals.fp = entitygame.globals;
	prog->numglobals = info->globalsize;
	prog->num_edicts = info->entities;
	prog->max_edicts = info->space;
	prog->limit_edicts = info->limit;
	prog->reserved_edicts = info->reserved;
	prog->edicts = calloc(info->limit, sizeof(*prog->edicts));
	prog->progs_mempool = (mempool_t *)&pools[1];
	prog->edictprivate_size = sizeof(edict_engineprivate_t);
	prog->edictprivate = Mem_Alloc(prog->progs_mempool, info->space * sizeof(edict_engineprivate_t));
	prog->edictsfields.fp = Mem_Alloc(prog->progs_mempool, info->space * info->fieldsize * sizeof(prvm_vec_t));
	saved_places(prog);
	memset(&prog->fieldoffsets, 0xff, sizeof(prog->fieldoffsets));
	memset(&prog->globaloffsets, 0xff, sizeof(prog->globaloffsets));
	prog->fieldoffsets.classname = info->classname;
	prog->fieldoffsets.message = 0;
	prog->globaloffsets.killed_monsters = 8;
	prog->globaloffsets.total_monsters = 9;
	prog->globaloffsets.self = 28;
	prog->globaloffsets.time = 29;
	prog->globaloffsets.require_spawnfunc_prefix = info->prefix;
	prog->funcoffsets.GameCommand = info->known[0];
	prog->funcoffsets.SV_OnEntityNoSpawnFunction = info->known[1];
	prog->funcoffsets.SV_OnEntityPostSpawnFunction = info->known[2];
	prog->funcoffsets.SV_OnEntityPreSpawnFunction = info->known[3];
	prog->depth = info->depth;
	for (i = 0;i < 4;i++)
	{
		prog->stack[i].f = info->functions + 1 + i;
		prog->stack[i].s = 10 + i;
	}
	prog->xfunction = info->functions + 1;
	prog->xstatement = 9;
	prog->leaktest_active = info->leaks;
	prog->loadintoworld = info->world;
	prog->begin_increase_edicts = entitygame_grow;
	prog->end_increase_edicts = entitygame_grow;
	prog->init_edict = entitygame_prepare;
	prog->free_edict = entitygame_free;
	prog->count_edicts = entitygame_count;
	prog->load_edict = entitygame_wants;
	prog->ExecuteProgram = entitygame_execute;
	prog->error_cmd = Host_Error;
	// For saved games.
	if (!svs.clients)
		svs.clients = calloc(1, sizeof(*svs.clients));
	Mem_ExpandableArray_NewArray(&prog->stringbuffersarray, prog->progs_mempool, sizeof(prvm_stringbuffer_t), 64);
	return prog;
}

size_t oracle_definition_layout(size_t *out)
{
#define P(field) offsetof(prvm_prog_t, field)
	size_t layout[] =
	{
		P(starttime), P(fielddefs), P(globaldefs), P(numglobaldefs), P(numfielddefs), P(num_edicts), P(limit_edicts),
		P(reserved_edicts), P(loadintoworld), P(leaktest_active), P(init_edict), P(free_edict), P(count_edicts), P(load_edict),
		P(funcoffsets.GameCommand), P(funcoffsets.SV_OnEntityNoSpawnFunction),
		P(funcoffsets.SV_OnEntityPostSpawnFunction), P(funcoffsets.SV_OnEntityPreSpawnFunction),
		P(globaloffsets.require_spawnfunc_prefix), P(globaloffsets.self), P(globaloffsets.time),
		P(fieldoffsets.classname), sizeof(mdef_t), offsetof(mdef_t, ofs), offsetof(mdef_t, s_name),
		sizeof(prvm_edict_t), offsetof(prvm_edict_t, freetime), offsetof(prvm_edict_t, priv), offsetof(prvm_edict_t, fields),
		offsetof(edict_engineprivate_t, allocation_origin),
	};
#undef P

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For benchmarks, whose functions do nothing.
void oracle_quiet_entities(void)
{
	entitygame.quiet = quiet_links = true;
}

void oracle_entity_settings(double realtime, double time, int developers, int parsing, qbool dump, float startup, qbool never, const char *noescapes)
{
	host.realtime = realtime;
	sv.time = time;
	developer.integer = developers;
	developer_entityparsing.integer = parsing;
	prvm_breakpointdump.integer = c_prvm_breakpointdump.integer = dump;
	prvm_reuseedicts_startuptime.value = c_prvm_reuseedicts_startuptime.value = startup;
	prvm_reuseedicts_neverinsameframe.integer = c_prvm_reuseedicts_neverinsameframe.integer = never;
	sv_entfields_noescapes.string = c_sv_entfields_noescapes.string = noescapes;
}

// Saves a program from the list of the original as if it were in the usual one.
void c_SV_Savegame_to(prvm_prog_t *prog, const char *name);
void oracle_save_program(prvm_prog_t *prog, const char *name)
{
	prvm_prog_t *usual = prvm_prog_list + (prog - c_prvm_prog_list);
	prvm_prog_t *other = malloc(sizeof(*other));

	*other = *usual;
	*usual = *prog;
	c_SV_Savegame_to(usual, name);
	*prog = *usual;
	*usual = *other;
	free(other);
}

// A command. Without words, there is only one setting afterwards.
cmd_state_t *oracle_entity_command(int argc, const char *const *argv, const char *args)
{
	cmd_state_t *command = oracle_setting_command(&entitygame.settings, CF_SERVER, argc, argv);

	command->args = args;
	if (!argc)
	{
		memset(&entitygame.settings, 0, sizeof(entitygame.settings));
		Cvar_Get(&entitygame.settings, "fixed", "5", CF_SERVER | CF_READONLY, NULL);
	}
	return command;
}

// Prints everything about the entities and variables.
void oracle_print_entities(const prvm_prog_t *prog)
{
	const cvar_t *var;
	int i, k;

	Con_Printf("%i of %i, depth %i, %s%s\n", prog->num_edicts, prog->max_edicts, prog->depth, prog->statestring ? "state" : "", prog->loadintoworld ? " world" : "");
	Con_Printf("break %i %i, global %i %i %08x %08x %08x", prog->break_statement, prog->break_stack_index, prog->watch_global, prog->watch_global_type,
		prog->watch_global_value.ivector[0], prog->watch_global_value.ivector[1], prog->watch_global_value.ivector[2]);
	Con_Printf(", field %i %i %i %08x %08x %08x\n", prog->watch_edict, prog->watch_field, prog->watch_field_type,
		prog->watch_edictfield_value.ivector[0], prog->watch_edictfield_value.ivector[1], prog->watch_edictfield_value.ivector[2]);
	print_bits("globals", prog->globals.fp, prog->numglobals);
	for (i = 0;i < prog->max_edicts;i++)
	{
		const prvm_edict_t *ed = prog->edicts + i;
		const char *origin = ed->priv.required->allocation_origin;

		for (k = 0;k < prog->entityfields && !ed->fields.ip[k];k++)
			;
		if (k == prog->entityfields && !ed->free && !ed->freetime && !origin)
			continue;
		Con_Printf("entity %i%s %a \"%s\"", i, ed->free ? " free" : "", ed->freetime, origin ? origin : "none");
		print_bits("", ed->fields.fp, prog->entityfields);
	}
	for (i = 0;i < prog->numknownstrings;i++)
		Con_Printf("text %i \"%s\"\n", i, prog->knownstrings[i] ? prog->knownstrings[i] : "none");
	for (var = entitygame.settings.vars;var;var = var->next)
		Con_Printf("setting %s %x \"%s\"\n", var->name, var->flags, var->string);
}

// For gl_rmain_framedata.rs: buffers that keep what is copied to them.

#define FRAME_SETTINGS \
{ \
	{CF_CLIENT, "r_buffermegs_vertex", "4", ""}, \
	{CF_CLIENT, "r_buffermegs_index16", "1", ""}, \
	{CF_CLIENT, "r_buffermegs_index32", "1", ""}, \
	{CF_CLIENT, "r_buffermegs_uniform", "0.25", ""}, \
}

cvar_t r_framedatasize = {CF_CLIENT, "r_framedatasize", "0.5", ""}, c_r_framedatasize = {CF_CLIENT, "r_framedatasize", "0.5", ""};
cvar_t r_buffermegs[R_BUFFERDATA_COUNT] = FRAME_SETTINGS, c_r_buffermegs[R_BUFFERDATA_COUNT] = FRAME_SETTINGS;
r_refdef_t c_r_refdef;
int r_uniformbufferalignment = 32;
static qbool quiet_buffers;

// Sets one of the settings for both versions: the size of the memory, or that of a kind of buffer.
void oracle_set_frame_size(int kind, float megabytes)
{
	oracle_change_value(kind < 0 ? &r_framedatasize : &r_buffermegs[kind], megabytes);
	oracle_change_value(kind < 0 ? &c_r_framedatasize : &c_r_buffermegs[kind], megabytes);
}

// The statistics of the C version, or of the Rust version.
int *oracle_frame_statistics(qbool c)
{
	return c ? c_r_refdef.stats : r_refdef.stats;
}

void oracle_quiet_buffers(qbool quiet)
{
	quiet_buffers = quiet;
}

const unsigned char *oracle_buffer_data(const r_meshbuffer_t *buffer)
{
	return (const unsigned char *)buffer->devicebuffer;
}

r_meshbuffer_t *R_Mesh_CreateMeshBuffer(const void *data, size_t size, const char *name, qbool isindexbuffer, qbool isuniformbuffer, qbool isdynamic, qbool isindex16)
{
	r_meshbuffer_t *buffer = (r_meshbuffer_t *)calloc(1, sizeof(*buffer));

	if (!buffer || !(buffer->devicebuffer = calloc(size, 1)))
		abort();
	buffer->size = size;
	if (!quiet_buffers)
		Con_Printf("new buffer %s, %i bytes, %i %i %i %i %i\n", name, (int)size, data != NULL, isindexbuffer, isuniformbuffer, isdynamic, isindex16);
	return buffer;
}

void R_Mesh_UpdateMeshBuffer(r_meshbuffer_t *buffer, const void *data, size_t size, qbool subdata, size_t offset)
{
	if (offset + size > buffer->size)
		abort();
	if (data)
		memcpy((unsigned char *)buffer->devicebuffer + offset, data, size);
	if (!quiet_buffers)
		Con_Printf("copy %i bytes to %i of %i, %i %i\n", (int)size, (int)offset, (int)buffer->size, data != NULL, subdata);
}

void R_Mesh_DestroyMeshBuffer(r_meshbuffer_t *buffer)
{
	if (!quiet_buffers)
		Con_Printf("free a buffer of %i bytes\n", (int)buffer->size);
	free(buffer->devicebuffer);
	free(buffer);
}

// For model_shared_mesh.rs

cvar_t gl_paranoid;

void c_R_BufferData_NewFrame(void);
r_meshbuffer_t *c_R_BufferData_Store(size_t datasize, const void *data, r_bufferdata_type_t type, int *returnbufferoffset);

// The C version uses the C version of this, too.
r_meshbuffer_t *R_BufferData_Store(size_t datasize, const void *data, r_bufferdata_type_t type, int *returnbufferoffset)
{
	return c_R_BufferData_Store(datasize, data, type, returnbufferoffset);
}

void R_Mod_DrawSky(entity_render_t *ent)
{
}

void R_Mod_DrawAddWaterPlanes(entity_render_t *ent)
{
}

// A model for a dynamic mesh without anything in it.
model_t *oracle_new_mesh(void)
{
	model_t *model = (model_t *)calloc(1, sizeof(*model));

	if (!model)
		abort();
	resizes = true;
	dp_strlcpy(model->name, "MESH", sizeof(model->name));
	model->mempool = r_main_mempool;
	return model;
}

void oracle_free_mesh(model_t *model)
{
	surfmesh_t *mesh = &model->surfmesh;
	void *memory[] =
	{
		model->data_textures, model->data_surfaces, model->modelsurfaces_sorted, mesh->data_vertex3f, mesh->data_svector3f,
		mesh->data_tvector3f, mesh->data_normal3f, mesh->data_texcoordtexture2f, mesh->data_texcoordlightmap2f,
		mesh->data_lightmapcolor4f, mesh->data_vertexhash, mesh->data_element3s, mesh->data_element3i,
	};
	size_t i;

	for (i = 0;i < sizeof(memory) / sizeof(memory[0]);i++)
		_Mem_Free(memory[i], __FILE__, __LINE__);
	free(model);
}

// Whether to look for mistakes, whether the screen is drawn, and whether materials are found.
void oracle_set_mesh(qbool paranoid, int draw2dstage, qbool found)
{
	gl_paranoid.integer = paranoid;
	r_refdef.draw2dstage = draw2dstage;
	lightning.found = found;
}

// How much memory this thread got so far, and how much is still there.
int oracle_mesh_blocks(void)
{
	return block;
}

// The sign and the other bits of a NaN that is calculated depend on the compiler, so all that are in
// calculated directions count as the same one.
static void print_directions(const char *what, const void *data, size_t size)
{
	unsigned int *bits = (unsigned int *)calloc(1, size + 1);
	size_t i;

	if (!bits)
		abort();
	memcpy(bits, data, size);
	for (i = 0;i < size / sizeof(*bits);i++)
		if ((bits[i] & 0x7fffffff) > 0x7f800000)
			bits[i] = 0x7fc00000;
	Con_Printf("%s: %i bytes, %04x\n", what, (int)size, CRC_Block((const unsigned char *)bits, size));
	free(bits);
}

static void print_array(const char *what, const void *data, size_t size)
{
	if (data && (!strcmp(what, "s") || !strcmp(what, "t") || !strcmp(what, "normals")))
	{
		print_directions(what, data, size);
		return;
	}
	Con_Printf("%s: %i bytes, %04x\n", what, (int)size, data ? CRC_Block((const unsigned char *)data, size) : 0x10000);
}

static void print_buffer(const char *what, const r_meshbuffer_t *buffer, int offset, size_t size)
{
	Con_Printf("buffer at %i for ", offset);
	print_array(what, buffer ? (const unsigned char *)buffer->devicebuffer + offset : NULL, size);
}

// Prints all of a model that the functions for dynamic meshes change. Another texture is one that
// the model doesn't have in its list.
void oracle_print_mesh(const model_t *model, const texture_t *others)
{
	const surfmesh_t *mesh = &model->surfmesh;
	size_t vertices = mesh->num_vertices, triangles = mesh->num_triangles;
	int i;

	Con_Printf("%i of %i textures, %i of %i surfaces\n", model->num_textures, model->max_textures, model->num_surfaces, model->max_surfaces);
	Con_Printf("%i of %i vertices, %i of %i triangles\n", mesh->num_vertices, mesh->max_vertices, mesh->num_triangles, mesh->max_triangles);
	Con_Printf("sky %i, water %i\n", model->DrawSky == R_Mod_DrawSky, model->DrawAddWaterPlanes == R_Mod_DrawAddWaterPlanes);
	Con_Printf("no sky %i, no water %i\n", model->DrawSky == NULL, model->DrawAddWaterPlanes == NULL);
	for (i = 0;i < model->num_textures;i++)
	{
		const texture_t *texture = model->data_textures + i;
		print_texture("texture", texture);
		Con_Printf("%x %x, %x %x, %i %x %x\n", texture->basematerialflags, texture->currentmaterialflags, texture->customblendfunc[0], texture->customblendfunc[1], texture->mesh_drawflag, texture->mesh_defaulttexflags, texture->mesh_defaultmaterialflags);
	}
	for (i = 0;i < model->num_surfaces;i++)
	{
		const msurface_t *surface = model->data_surfaces + i;
		qbool other = surface->texture >= others && surface->texture < others + 4;
		Con_Printf("surface %i: %i from %i, %i from %i, texture %i of %i, %i, sorted %i\n", i, surface->num_vertices, surface->num_firstvertex, surface->num_triangles, surface->num_firsttriangle, (int)(surface->texture - (other ? others : model->data_textures)), other, surface->included, model->modelsurfaces_sorted[i]);
		print_floats("box", surface->mins, 6);
	}
	Con_Printf("%i to %i\n", model->submodelsurfaces_start, model->submodelsurfaces_end);
	print_floats("size", model->normalmins, 18);
	print_floats("radius", &model->radius, 2);
	print_array("positions", mesh->data_vertex3f, vertices * sizeof(float[3]));
	print_array("s", mesh->data_svector3f, vertices * sizeof(float[3]));
	print_array("t", mesh->data_tvector3f, vertices * sizeof(float[3]));
	print_array("normals", mesh->data_normal3f, vertices * sizeof(float[3]));
	print_array("texcoords", mesh->data_texcoordtexture2f, vertices * sizeof(float[2]));
	print_array("lightmap", mesh->data_texcoordlightmap2f, vertices * sizeof(float[2]));
	print_array("colors", mesh->data_lightmapcolor4f, vertices * sizeof(float[4]));
	print_array("elements", mesh->data_element3i, triangles * sizeof(int[3]));
	print_array("short elements", mesh->data_element3s, triangles * sizeof(short[3]));
	print_array("table", mesh->data_vertexhash, mesh->num_vertexhashsize * sizeof(int));
}

// Prints the buffers for a model.
void oracle_print_mesh_buffers(const model_t *model)
{
	const surfmesh_t *mesh = &model->surfmesh;
	size_t vertices = mesh->num_vertices, triangles = mesh->num_triangles;

	print_buffer("short elements", mesh->data_element3s_indexbuffer, mesh->data_element3s_bufferoffset, triangles * sizeof(short[3]));
	print_buffer("elements", mesh->data_element3i_indexbuffer, mesh->data_element3i_bufferoffset, triangles * sizeof(int[3]));
	print_buffer("positions", mesh->data_vertex3f_vertexbuffer, mesh->data_vertex3f_bufferoffset, vertices * sizeof(float[3]));
	print_buffer("s", mesh->data_svector3f_vertexbuffer, mesh->data_svector3f_bufferoffset, vertices * sizeof(float[3]));
	print_buffer("t", mesh->data_tvector3f_vertexbuffer, mesh->data_tvector3f_bufferoffset, vertices * sizeof(float[3]));
	print_buffer("normals", mesh->data_normal3f_vertexbuffer, mesh->data_normal3f_bufferoffset, vertices * sizeof(float[3]));
	print_buffer("texcoords", mesh->data_texcoordtexture2f_vertexbuffer, mesh->data_texcoordtexture2f_bufferoffset, vertices * sizeof(float[2]));
	print_buffer("lightmap", mesh->data_texcoordlightmap2f_vertexbuffer, mesh->data_texcoordlightmap2f_bufferoffset, vertices * sizeof(float[2]));
	print_buffer("colors", mesh->data_lightmapcolor4f_vertexbuffer, mesh->data_lightmapcolor4f_bufferoffset, vertices * sizeof(float[4]));
	print_buffer("bones", mesh->data_skeletalindex4ub_vertexbuffer, mesh->data_skeletalindex4ub_bufferoffset, vertices * 4);
	print_buffer("weights", mesh->data_skeletalweight4ub_vertexbuffer, mesh->data_skeletalweight4ub_bufferoffset, vertices * 4);
}

// Puts data for bones into a model, or takes it away.
void oracle_set_mesh_bones(model_t *model, unsigned char *bones, unsigned char *weights)
{
	model->surfmesh.data_skeletalindex4ub = bones;
	model->surfmesh.data_skeletalweight4ub = weights;
}

// Replaces a number in a triangle.
void oracle_break_mesh(model_t *model, int element, int vertex)
{
	model->surfmesh.data_element3i[element] = vertex;
}

// Materials for surfaces that no model has in its list.
texture_t *oracle_mesh_textures(void)
{
	static texture_t textures[4];
	static const int flags[4] = {0, MATERIALFLAG_SKY | MATERIALFLAG_CAMERA, MATERIALFLAG_REFLECTION, MATERIALFLAG_WATERSHADER | MATERIALFLAG_CAMERA | MATERIALFLAG_REFRACTION};
	int i;

	for (i = 0;i < 4;i++)
		textures[i].basematerialflags = flags[i];
	return textures;
}

size_t oracle_mesh_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(texture_t), sizeof(msurface_t), offsetof(msurface_t, included), offsetof(texture_t, customblendfunc),
		offsetof(texture_t, mesh_drawflag), offsetof(texture_t, mesh_defaulttexflags), offsetof(texture_t, mesh_defaultmaterialflags),
		offsetof(model_t, submodelsurfaces_start), offsetof(model_t, modelsurfaces_sorted), offsetof(model_t, max_textures),
		offsetof(model_t, max_surfaces), offsetof(model_t, DrawSky), offsetof(model_t, DrawAddWaterPlanes),
		offsetof(model_t, surfmesh), offsetof(surfmesh_t, data_texcoordtexture2f), offsetof(surfmesh_t, data_lightmapcolor4f),
		offsetof(surfmesh_t, data_element3i_indexbuffer), offsetof(surfmesh_t, data_element3s), offsetof(surfmesh_t, data_vertex3f_vertexbuffer),
		offsetof(surfmesh_t, data_skeletalweight4ub_bufferoffset), offsetof(surfmesh_t, num_vertexhashsize),
		offsetof(surfmesh_t, data_vertexhash), offsetof(surfmesh_t, max_vertices), offsetof(surfmesh_t, max_triangles),
		MATERIALFLAG_SKY, MATERIALFLAG_WATERSHADER | MATERIALFLAG_REFRACTION | MATERIALFLAG_REFLECTION | MATERIALFLAG_CAMERA,
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For model_shared_geometry.rs

// Chooses the model that is loaded, whether to look for mistakes, and whether there is a client.
void oracle_load_geometry(model_t *mod, qbool paranoid, qbool dedicated)
{
	resizes = true;
	loadmodel = mod;
	gl_paranoid.integer = paranoid;
	cls.state = dedicated ? ca_dedicated : ca_disconnected;
}

// Prints where the arrays of a mesh are in the only block of memory that it has.
void oracle_print_mesh_places(const surfmesh_t *mesh)
{
	const void *places[] =
	{
		mesh->data_vertex3f, mesh->data_svector3f, mesh->data_tvector3f, mesh->data_normal3f, mesh->data_texcoordtexture2f,
		mesh->data_texcoordlightmap2f, mesh->data_lightmapcolor4f, mesh->data_lightmapoffsets, mesh->data_element3i,
		mesh->data_element3s,
	};
	char *block = NULL;
	size_t i;

	Con_Printf("%i vertices, %i triangles\n", mesh->num_vertices, mesh->num_triangles);
	for (i = 0;i < sizeof(places) / sizeof(places[0]);i++)
	{
		if (places[i] && !block)
		{
			block = (char *)places[i];
			Con_Printf("%i bytes\n", (int)oracle_memory_size(block));
		}
		Con_Printf("place %i\n", places[i] ? (int)((const char *)places[i] - block) : -1);
	}
	_Mem_Free(block, __FILE__, __LINE__);
}

void oracle_print_shadow_mesh(const shadowmesh_t *mesh)
{
	size_t vertices = mesh->numverts * sizeof(float[3]), elements = mesh->numtriangles * 3;
	int i;

	Con_Printf("pool %i, %i of %i vertices, %i of %i triangles\n", mesh->mempool == r_main_mempool, mesh->numverts, mesh->maxverts, mesh->numtriangles, mesh->maxtriangles);
	Con_Printf("arrays %i %i %i, tables %i %i\n", !!mesh->vertex3f, !!mesh->element3i, !!mesh->element3s, !!mesh->vertexhashtable, !!mesh->vertexhashentries);
	print_array("vertices", mesh->vertex3f, vertices);
	print_array("elements", mesh->element3i, elements * sizeof(int));
	print_array("short elements", mesh->element3s, elements * sizeof(short));
	print_buffer("vertices", mesh->vbo_vertexbuffer, mesh->vbooffset_vertex3f, vertices);
	print_buffer("elements", mesh->element3i_indexbuffer, mesh->element3i_bufferoffset, elements * sizeof(int));
	print_buffer("short elements", mesh->element3s_indexbuffer, mesh->element3s_bufferoffset, elements * sizeof(short));
	for (i = 0;i < 6;i++)
		Con_Printf("side %i %i\n", mesh->sideoffsets[i], mesh->sidetotals[i]);
}

// Frees the buffers that a model has now.
void oracle_free_mesh_buffers(model_t *model)
{
	surfmesh_t *mesh = &model->surfmesh;

	if (mesh->data_vertex3f_vertexbuffer)
		R_Mesh_DestroyMeshBuffer(mesh->data_vertex3f_vertexbuffer);
	if (mesh->data_element3i_indexbuffer)
		R_Mesh_DestroyMeshBuffer(mesh->data_element3i_indexbuffer);
	if (mesh->data_element3s_indexbuffer)
		R_Mesh_DestroyMeshBuffer(mesh->data_element3s_indexbuffer);
}

// For prvm_cmds_buffers.rs

// Prepares a program for functions about lists of texts. It has some settings, and a file with the
// number 1.
void oracle_start_lists(prvm_prog_t *prog, prvm_vec_t *globals)
{
	static cvar_t settings[] =
	{
		{0, "cl_a"}, {0, "cl_bob"}, {0, "cl_fov"}, {0, "r_fov"}, {0, "r_glsl"}, {0, "sv_a"}, {0, "sv_ab"}, {0, "sv_fov_x"},
	};
	static cvar_state_t list;
	static cmd_state_t commands = {.cvars = &list};
	static qfile_t file;
	int i;

	resizes = true;
	for (i = 0;i + 1 < (int)(sizeof(settings) / sizeof(settings[0]));i++)
		settings[i].next = settings + i + 1;
	list.vars = settings;
	prog->console_cmd = &commands;
	prog->progs_mempool = oracle_pool();
	prog->globals.fp = globals;
	prog->error_cmd = Host_Error;
	prog->openfiles[1] = &file;
	Mem_ExpandableArray_NewArray(&prog->stringbuffersarray, prog->progs_mempool, sizeof(prvm_stringbuffer_t), 64);
}

// Prints all lists of a program.
void oracle_print_lists(prvm_prog_t *prog)
{
	int i, k;

	for (i = 0;i < (int)Mem_ExpandableArray_IndexRange(&prog->stringbuffersarray);i++)
	{
		prvm_stringbuffer_t *list = Mem_ExpandableArray_RecordAtIndex(&prog->stringbuffersarray, i);

		if (!list)
			continue;
		Con_Printf("list %i flags %i, %i of %i, %s\n", i, list->flags, list->num_strings, list->max_strings, list->origin ? list->origin : "no origin");
		if (!list->strings != !list->max_strings)
			Con_Print("wrong space\n");
		for (k = 0;k < list->num_strings;k++)
			if (list->strings[k])
				Con_Printf("%i \"%.60s\" %i\n", k, list->strings[k], (int)strlen(list->strings[k]));
	}
}

// For image.c. The original has a size of its own.

extern int c_image_width, c_image_height;
cvar_t r_fixtrans_auto;
cvar_t developer_texturelogging;
static struct { char names[256]; int open; } search;

// The names have a line break behind them, and are what a search finds.
void oracle_prepare_images(int fix, int log, int loading, const char *names)
{
	r_fixtrans_auto.integer = fix;
	developer_texturelogging.integer = log;
	developer_loading.integer = loading;
	dp_strlcpy(search.names, names, sizeof(search.names));
	clear_temporary = true; // parts of images that aren't in the file
	show_truncated = true;
	asked_name[0] = 0;
}

int oracle_open_searches(void)
{
	return search.open;
}

// The first bytes are the width, the height, what is left of the level, and whether it works.
static unsigned char *load_other_image(const char *format, const unsigned char *f, int filesize, int *miplevel)
{
	unsigned char *data;
	int i;

	Con_Printf("%s, %i bytes, level %i\n", format, filesize, *miplevel);
	if (filesize < 4)
		return NULL;
	image_width = c_image_width = f[0];
	image_height = c_image_height = f[1];
	*miplevel = min(*miplevel, f[2]);
	if (!f[3])
		return NULL;
	data = (unsigned char *)Mem_Alloc(tempmempool, f[0] * f[1] * 4);
	for (i = 0;i < f[0] * f[1] * 4;i++)
		data[i] = f[4 + i % (filesize - 4)];
	return data;
}

unsigned char *PNG_LoadImage_BGRA(const unsigned char *f, int filesize, int *miplevel)
{
	return load_other_image("png", f, filesize, miplevel);
}

unsigned char *JPEG_LoadImage_BGRA(const unsigned char *f, int filesize, int *miplevel)
{
	return load_other_image("jpeg", f, filesize, miplevel);
}

int R_PicmipForFlags(int flags)
{
	Con_Printf("level for %x\n", flags);
	return flags & 3;
}

void CL_KeepaliveMessage(qbool readmessages)
{
	Con_Printf("keep alive %i\n", readmessages);
}

qbool FS_WriteFileInBlocks(const char *filename, const void *const *data, const fs_offset_t *len, size_t count)
{
	size_t i;

	Con_Printf("write %s", filename);
	for (i = 0;i < count;i++)
		Con_Printf(", %i bytes %x", (int)len[i], hash_bytes(data[i], len[i]));
	Con_Printf("\n");
	return filename[0] != 'x';
}

qbool FS_WriteFile(const char *filename, const void *data, fs_offset_t len)
{
	return FS_WriteFileInBlocks(filename, &data, &len, 1);
}

fssearch_t *FS_Search(const char *pattern, int caseinsensitive, int quiet, const char *packfile)
{
	fssearch_t *result;
	char *name, *end;

	Con_Printf("search %s, %i %i %i\n", pattern, caseinsensitive, quiet, packfile != NULL);
	if (!search.names[0])
		return NULL;
	result = calloc(1, sizeof(*result));
	result->filenamesbuffer = strdup(search.names);
	result->filenames = calloc(16, sizeof(char *));
	for (name = result->filenamesbuffer;(end = strchr(name, '\n'));name = end + 1)
	{
		*end = 0;
		result->filenames[result->numfilenames++] = name;
	}
	search.open++;
	return result;
}

void FS_FreeSearch(fssearch_t *result)
{
	free(result->filenames);
	free(result->filenamesbuffer);
	free(result);
	search.open--;
}

// The Rust version of the files in fs.c calls C functions that are only in fs_files.c of the same
// library. Linkers that go through libraries once, as on Windows, have to take them before that.
qbool FS_ZlibLoaded(void);
qbool (*const oracle_file_functions)(void) = FS_ZlibLoaded;

// For model_shared_materials.rs

cvar_t mod_noshader_default_offsetmapping;
cvar_t mod_q3shader_default_offsetmapping;
cvar_t mod_q3shader_default_offsetmapping_scale;
cvar_t mod_q3shader_default_offsetmapping_bias;
cvar_t mod_q3shader_default_polygonoffset;
cvar_t mod_q3shader_default_polygonfactor;
cvar_t mod_q3shader_default_refractive_index;
cvar_t mod_q3shader_force_addalpha;
cvar_t mod_q3shader_force_terrain_alphaflag;

// Chooses the model that is loaded and the settings, of which most are on or off.
void oracle_set_materials(model_t *mod, unsigned int settings, float number, int log, int insane, int extra, qbool dedicated)
{
	resizes = true;
	show_truncated = false;
	loadmodel = mod;
	mod_noshader_default_offsetmapping.value = settings & 1;
	mod_q3shader_default_offsetmapping.value = settings >> 1 & 1;
	mod_q3shader_force_addalpha.integer = settings >> 2 & 1;
	mod_q3shader_force_terrain_alphaflag.integer = settings >> 3 & 1;
	mod_q3shader_default_offsetmapping_scale.value = number;
	mod_q3shader_default_offsetmapping_bias.value = number * 0.1f;
	mod_q3shader_default_polygonoffset.value = number * 0.3f;
	mod_q3shader_default_polygonfactor.value = number * 0.7f;
	mod_q3shader_default_refractive_index.value = number * 1.1f;
	developer_loading.integer = log;
	developer_insane.integer = insane;
	developer_extra.integer = extra;
	cls.state = dedicated ? ca_dedicated : ca_disconnected;
	skinframes[2].base = (rtexture_t *)&skinframes[2];
	replaced_images = 4;
	skinframes[3].hasalpha = true;
}

void oracle_free_materials(mempool_t **pool)
{
	size_t bytes;

	if (*pool)
		oracle_program_memory(0, &bytes, true);
	*pool = NULL;
}

rtexture_t *R_GetCubemap(const char *basename)
{
	Con_Printf("cubemap %s\n", basename);
	return (rtexture_t *)&skinframes[0];
}

int Mod_Q2BSP_SuperContentsFromNativeContents(int nativecontents)
{
	Con_Printf("contents %i\n", nativecontents);
	return nativecontents * 3;
}

// Prints all numbers but zeros, with their places.
static void print_words(const void *data, size_t size)
{
	unsigned int word;
	size_t i;

	for (i = 0;i < size / sizeof(word);i++)
	{
		memcpy(&word, (const char *)data + i * sizeof(word), sizeof(word));
		if (word)
			Con_Printf(" %i:%x", (int)i, word);
	}
	Con_Printf("\n");
}

static int skin_number(const skinframe_t *skin)
{
	return skin ? (int)(skin - skinframes) : -1;
}

// Which layer of a texture this is.
static int pass_number(const texture_t *texture, const texture_shaderpass_t *pass)
{
	int i;

	for (i = 0;i < 8 && pass;i++)
		if (texture->shaderpasses[i] == pass)
			return i;
	return pass ? -2 : -1;
}

void oracle_print_material(const texture_t *texture)
{
	texture_t copy = *texture;
	int i, j;

	Con_Printf("%s, layer %i, behind %i, skins %i %i, itself %i, cube %i\n", texture->name, pass_number(texture, texture->materialshaderpass), pass_number(texture, texture->backgroundshaderpass), skin_number(texture->currentskinframe), skin_number(texture->backgroundcurrentskinframe), texture->currentframe == texture, texture->reflectcubetexture == (rtexture_t *)&skinframes[0]);
	copy.materialshaderpass = copy.backgroundshaderpass = NULL;
	copy.currentskinframe = copy.backgroundcurrentskinframe = NULL;
	copy.currentframe = NULL;
	copy.reflectcubetexture = NULL;
	memset(copy.shaderpasses, 0, sizeof(copy.shaderpasses));
	print_words(&copy, sizeof(copy));
	for (i = 0;i < 8;i++)
	{
		const texture_shaderpass_t *pass = texture->shaderpasses[i];
		if (!pass)
			continue;
		Con_Printf("layer %i: %i %g %i, %x %x, skins", i, pass->alphatest, pass->framerate, pass->numframes, pass->blendfunc[0], pass->blendfunc[1]);
		for (j = 0;j < TEXTURE_MAXFRAMES;j++)
			if (pass->skinframes[j] || j < pass->numframes)
				Con_Printf(" %i", skin_number(pass->skinframes[j]));
		print_words(&pass->rgbgen, offsetof(texture_shaderpass_t, tcmods) + sizeof(pass->tcmods) - offsetof(texture_shaderpass_t, rgbgen));
	}
}

void oracle_print_skins(const skinfile_t *skin)
{
	const skinfileitem_t *item;

	for (;skin;skin = skin->next)
	{
		Con_Printf("skin\n");
		for (item = skin->items;item;item = item->next)
			Con_Printf("%s: %s\n", item->name, item->replacement);
	}
	Con_Printf("%i skins, sky %s\n", loadmodel->numskins, loadmodel->brush.skybox);
}

size_t oracle_material_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(texture_t), offsetof(texture_t, basealpha), offsetof(texture_t, shaderpasses), offsetof(texture_t, startpreshaderpass),
		offsetof(texture_t, reflectcubetexture), offsetof(texture_t, reflectmin), offsetof(texture_t, r_water_waterscroll),
		offsetof(texture_t, refractive_index), offsetof(texture_t, deforms), offsetof(texture_t, rtlightambient),
		offsetof(texture_t, q2contents), offsetof(texture_t, biaspolygonfactor), offsetof(texture_t, biaspolygonoffset),
		sizeof(texture_shaderpass_t), offsetof(texture_shaderpass_t, skinframes), offsetof(texture_shaderpass_t, tcmods),
		sizeof(skinfile_t), offsetof(skinfile_t, items), sizeof(skinfileitem_t), offsetof(skinfileitem_t, replacement),
		offsetof(skinframe_t, base), offsetof(skinframe_t, hasalpha), offsetof(model_t, brush.skybox), offsetof(model_t, numskins),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For model_alias.c: a renderer that prints which images it gets, or of which only addresses matter.

cvar_t r_mipskins;
cvar_t r_fullbrights;
cvar_t r_smoothnormals_areaweighting;
cvar_t r_nolerp_list;

void R_Mod_Draw(entity_render_t *ent)
{
}

void R_Mod_DrawDepth(entity_render_t *ent)
{
}

void R_Mod_DrawDebug(entity_render_t *ent)
{
}

void R_Mod_DrawPrepass(entity_render_t *ent)
{
}

void R_Mod_CompileShadowMap(entity_render_t *ent, vec3_t relativelightorigin, vec3_t relativelightdirection, float lightradius, int numsurfaces, const int *surfacelist)
{
}

void R_Mod_DrawShadowMap(int side, entity_render_t *ent, const vec3_t relativelightorigin, const vec3_t relativelightdirection, float lightradius, int modelnumsurfaces, const int *modelsurfacelist, const unsigned char *surfacesides, const vec3_t lightmins, const vec3_t lightmaxs)
{
}

void R_Mod_DrawLight(entity_render_t *ent, int numsurfaces, const int *surfacelist, const unsigned char *trispvs)
{
}

#ifdef SSE_POSSIBLE
qbool Sys_HaveSSE(void)
{
	return true;
}
#endif

skinframe_t *R_SkinFrame_LoadInternalQuake(const char *name, int textureflags, int loadpantsandshirt, int loadglowtexture, const unsigned char *skindata, int width, int height)
{
	Con_Printf("Quake image %s, %x, %i %i, %i x %i: %x\n", name, textureflags, loadpantsandshirt, loadglowtexture, width, height, hash_bytes(skindata, (size_t)width * height));
	return &skinframes[1];
}

// The settings for models, how many of 8 images replace others, and whether materials exist.
void oracle_set_aliases(int mipmaps, int fullbrights, int by_area, const char *unmixed, int extra, unsigned int replaced, qbool found)
{
	r_mipskins.integer = mipmaps;
	r_fullbrights.integer = fullbrights;
	r_smoothnormals_areaweighting.integer = by_area;
	r_nolerp_list.string = unmixed;
	developer_extra.integer = extra;
	replaced_images = replaced;
	lightning.found = found;
}

// Loads a file into a cleared model, whose memory belongs to a pool. Returns whether that ended with
// an error.
qbool oracle_load_alias(void (*load)(model_t *, void *, void *), model_t *mod, int version, const char *name, void *buffer, void *bufferend)
{
	memset(mod, 0, sizeof(*mod));
	dp_strlcpy(mod->name, name, sizeof(mod->name));
	mod->mempool = oracle_loader_pool(version);
	mod->lightmapscale = 1;
	loadmodel = mod;
	resizes = show_truncated = true;
	clear_temporary = true; // vertices that no triangle has
	if (setjmp(abortframe))
	{
		show_truncated = false;
		return true;
	}
	load(mod, buffer, bufferend);
	show_truncated = false;
	return false;
}

size_t oracle_alias_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(aliastag_t), offsetof(aliastag_t, matrixgl), sizeof(trivertx_t), offsetof(trivertx_t, lightnormalindex),
		sizeof(md3vertex_t), offsetof(md3vertex_t, pitch), offsetof(md3vertex_t, yaw),
		sizeof(texvecvertex_t), offsetof(texvecvertex_t, tvec), offsetof(md2frame_t, translate),
		offsetof(surfmesh_t, num_morphframes), offsetof(surfmesh_t, data_morphmd3vertex), offsetof(surfmesh_t, data_morphmdlvertex),
		offsetof(surfmesh_t, data_morphtexvecvertex), offsetof(surfmesh_t, data_morphmd2framesize6f),
		offsetof(surfmesh_t, num_morphmdlframescale), offsetof(surfmesh_t, num_morphmdlframetranslate),
		offsetof(model_t, skinscenes), offsetof(model_t, num_tags), offsetof(model_t, num_tagframes), offsetof(model_t, data_tags),
		offsetof(model_t, num_poses), offsetof(model_t, num_posescale), offsetof(model_t, num_poseinvscale),
		offsetof(model_t, AnimateVertices), offsetof(model_t, DrawDebug), offsetof(model_t, DrawPrepass),
		offsetof(model_t, CompileShadowMap), offsetof(model_t, DrawShadowMap), offsetof(model_t, DrawLight),
		offsetof(model_t, PointSuperContents), offsetof(model_t, nolerp), offsetof(model_t, effects), sizeof(model_t),
		mod_alias, ST_RAND, MATERIALFLAG_WALL, MATERIALFLAG_NODRAW, MATERIALFLAG_NOSHADOW, TEXF_ALPHA, TEXF_MIPMAP, TEXF_PICMIP,
		TEXF_COMPRESS, SUPERCONTENTS_SOLID, SUPERCONTENTS_OPAQUE,
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}

// For the loader of Quake 3 maps in model_brush.c.

unsigned char *mod_base;
cvar_t mod_bsp_portalize;
cvar_t mod_recalculatenodeboxes;
cvar_t mod_q3bsp_nolightmaps;
cvar_t mod_q3bsp_sRGBlightmaps;
cvar_t mod_q3bsp_lightmapmergepower;
cvar_t mod_q3bsp_lightgrid_texture;
cvar_t mod_q3bsp_curves_subdivisions_mintess;
cvar_t mod_q3bsp_curves_subdivisions_maxtess;
cvar_t mod_q3bsp_curves_subdivisions_maxvertices;
cvar_t mod_q3bsp_curves_subdivisions_tolerance;
cvar_t r_subdivisions_mintess;
cvar_t r_subdivisions_maxtess;
cvar_t r_subdivisions_maxvertices;
cvar_t r_subdivisions_tolerance;
cvar_t gl_texturecompression_q3bsplightmaps;
cvar_t gl_texturecompression_q3bspdeluxemaps;
cvar_t vid_sRGB;
cvar_t vid_sRGB_fallback;
rtexture_t *r_texture_blanknormalmap = (rtexture_t *)&map;

// Changes all settings: first those above, in the same order, then some that others have, too.
void oracle_set_map_loader(const float *values)
{
	cvar_t *settings[] =
	{
		&mod_bsp_portalize, &mod_recalculatenodeboxes, &mod_q3bsp_nolightmaps, &mod_q3bsp_sRGBlightmaps,
		&mod_q3bsp_lightmapmergepower, &mod_q3bsp_lightgrid_texture, &mod_q3bsp_curves_subdivisions_mintess,
		&mod_q3bsp_curves_subdivisions_maxtess, &mod_q3bsp_curves_subdivisions_maxvertices,
		&mod_q3bsp_curves_subdivisions_tolerance, &r_subdivisions_mintess, &r_subdivisions_maxtess,
		&r_subdivisions_maxvertices, &r_subdivisions_tolerance, &gl_texturecompression_q3bsplightmaps,
		&gl_texturecompression_q3bspdeluxemaps, &vid_sRGB, &vid_sRGB_fallback, &developer_extra, &developer_loading,
		&r_smoothnormals_areaweighting,
	};
	size_t i, count = sizeof(settings) / sizeof(settings[0]);

	for (i = 0;i < count;i++)
	{
		settings[i]->value = values[i];
		settings[i]->integer = (int)values[i];
	}
	cls.state = values[count] ? ca_dedicated : ca_disconnected;
	vid.sRGB3D = values[count + 1] != 0;
	vid.maxtexturesize_2d = (int)values[count + 2];
	map.picture_size = (int)values[count + 3];
	map.black = values[count + 4] != 0;
	map.other_picture = values[count + 5] ? "_0002" : NULL;
	lightning.found = values[count + 6] != 0;
}

static rtexture_t *map_texture(int width, int height)
{
	int i = map.texture_count++;

	if (i >= (int)(sizeof(map.textures) / sizeof(map.textures[0])))
		abort();
	map.textures[i].width = width;
	map.textures[i].height = height;
	return (rtexture_t *)&map.textures[i];
}

// Which texture this is, or -1 if there is none.
int oracle_map_texture(const void *texture)
{
	return !texture ? -1 : texture == (void *)&map ? -2 : (int)((const char *)texture - (const char *)map.textures) / (int)sizeof(map.textures[0]);
}

int R_TextureWidth(rtexture_t *texture)
{
	return map.textures[oracle_map_texture(texture)].width;
}

int R_TextureHeight(rtexture_t *texture)
{
	return map.textures[oracle_map_texture(texture)].height;
}

rtexture_t *R_LoadTexture3D(rtexturepool_t *rtexturepool, const char *identifier, int width, int height, int depth, const unsigned char *data, textype_t textype, int flags, int miplevel, const unsigned int *palette)
{
	Con_Printf("texture %s in pool %i, %i x %i x %i, %i %x %i %i: %x\n", identifier, rtexturepool == (rtexturepool_t *)&texture_pool, width, height, depth, textype, flags, miplevel, palette != NULL, hash_bytes(data, (size_t)width * height * depth * 4));
	return map_texture(width, height);
}

model_t *Mod_FindName(const char *name, const char *parentname)
{
	Con_Printf("model %s of %s\n", name, parentname);
	if (map.part_count >= 2048)
		abort();
	return &map.parts[map.part_count++];
}

void R_Mod_GetLightInfo(entity_render_t *ent, vec3_t relativelightorigin, float lightradius, vec3_t boxmins, vec3_t boxmaxs, vec3_t outmins, vec3_t outmaxs, int *outleaflist, unsigned char *outleafpvs, int *outnumleafspointer, int *outsurfacelist, unsigned char *outsurfacepvs, int *outnumsurfacespointer, unsigned char *outshadowtrispvs, unsigned char *outlighttrispvs, unsigned char *visitingleafpvs, int numfrustumplanes, const mplane_t *frustumplanes, qbool noocclusion)
{
}

// Loads a map into a cleared model, whose memory belongs to a pool. The models for its parts are in
// a list. Returns whether that ended with an error.
qbool oracle_load_map(void (*load)(model_t *, void *, void *), model_t *mod, int version, const char *name, void *buffer, void *bufferend, model_t *parts)
{
	qbool failed;

	map.used = true;
	map.texture_count = map.part_count = 0;
	map.parts = parts;
	failed = oracle_load_alias(load, mod, version, name, buffer, bufferend);
	map.used = false;
	return failed;
}

// Runs a function that can end with an error, for a model that is loaded.
qbool oracle_run_loader(void (*run)(void), model_t *mod)
{
	loadmodel = mod;
	resizes = true;
	if (setjmp(abortframe))
		return true;
	run();
	return false;
}

size_t oracle_map_layout(size_t *out)
{
	size_t layout[] =
	{
		sizeof(q3deffect_t), offsetof(q3deffect_t, brushindex), sizeof(q3dmodel_t), offsetof(q3dmodel_t, firstface),
		offsetof(q3dmodel_t, firstbrush), sizeof(q3mbrushside_t), offsetof(q3mbrushside_t, texture),
		offsetof(q3mbrush_t, numbrushsides), offsetof(q3mbrush_t, firstbrushside),
		offsetof(model_t, brush.isq3bsp), offsetof(model_t, brush.skymasking), offsetof(model_t, brush.entities), offsetof(model_t, brush.parentmodel),
		offsetof(model_t, brush.numsubmodels), offsetof(model_t, brush.submodels), offsetof(model_t, brush.num_leafbrushes),
		offsetof(model_t, brush.data_leafbrushes), offsetof(model_t, brush.num_portals), offsetof(model_t, brush.data_portals),
		offsetof(model_t, brush.num_portalpoints), offsetof(model_t, brush.data_portalpoints), offsetof(model_t, brush.num_brushsides),
		offsetof(model_t, brush.data_brushsides), offsetof(model_t, brush.SuperContentsFromNativeContents),
		offsetof(model_t, brush.NativeContentsFromSuperContents), offsetof(model_t, brush.GetPVS), offsetof(model_t, brush.FatPVS),
		offsetof(model_t, brush.BoxTouchingPVS), offsetof(model_t, brush.BoxTouchingLeafPVS), offsetof(model_t, brush.BoxTouchingVisibleLeafs),
		offsetof(model_t, brush.FindBoxClusters), offsetof(model_t, brush.LightPoint), offsetof(model_t, brush.FindNonSolidLocation),
		offsetof(model_t, brush.PointInLeaf), offsetof(model_t, brush.AmbientSoundLevelsForPoint), offsetof(model_t, brush.RoundUpToHullSize),
		offsetof(model_t, brush.TraceLineOfSight), offsetof(model_t, brush.supportwateralpha), offsetof(model_t, brush.qw_md4sum),
		offsetof(model_t, brush.qw_md4sum2),
		offsetof(model_t, brushq3.num_models), offsetof(model_t, brushq3.data_models), offsetof(model_t, brushq3.num_effects),
		offsetof(model_t, brushq3.data_effects), offsetof(model_t, brushq3.num_originallightmaps), offsetof(model_t, brushq3.num_mergedlightmaps),
		offsetof(model_t, brushq3.num_lightmapmergedwidthpower), offsetof(model_t, brushq3.num_lightmapmergedheightpower),
		offsetof(model_t, brushq3.num_lightmapmergedwidthheightdeluxepower), offsetof(model_t, brushq3.data_lightmaps),
		offsetof(model_t, brushq3.data_deluxemaps), offsetof(model_t, brushq3.num_lightgrid), offsetof(model_t, brushq3.data_lightgrid),
		offsetof(model_t, brushq3.num_lightgrid_cellsize), offsetof(model_t, brushq3.num_lightgrid_scale),
		offsetof(model_t, brushq3.num_lightgrid_imins), offsetof(model_t, brushq3.num_lightgrid_imaxs),
		offsetof(model_t, brushq3.num_lightgrid_isize), offsetof(model_t, brushq3.num_lightgrid_indexfromworld),
		offsetof(model_t, brushq3.lightgridtexturesize), offsetof(model_t, brushq3.lightgridworldtotexturematrix),
		offsetof(model_t, brushq3.lightgridtexture), offsetof(model_t, brushq3.deluxemapping),
		offsetof(model_t, brushq3.deluxemapping_modelspace), offsetof(model_t, brushq3.lightmapsize),
		offsetof(model_t, texturepool), offsetof(model_t, GetLightInfo), offsetof(model_t, TraceLineAgainstSurfaces),
		offsetof(model_t, soundfromcenter), offsetof(model_t, lit), offsetof(model_t, lightmapscale),
	};

	memcpy(out, layout, sizeof(layout));
	return sizeof(layout) / sizeof(layout[0]);
}
