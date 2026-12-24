// What Rust replacements need from `sv`, `svs` and `cl`, see bridge.c. Server and client
// both have this. cl_ents.c, cl_ents4.c, cl_ents5.c, cl_ents_nq.c, cl_ents_qw.c, phys.c, sv_ents.c and sv_ents_csqc.c use it,
// com_game.c for how the engine is built, model_sprite.c for whether it is a server, and
// r_explosion.c, r_lightning.c, r_sky.c, r_sprites.c and r_stats.c for the scene.

#include "quakedef.h"
#include "sbar.h"

prvm_prog_t *Bridge_ClientProgram(void);
qbool Bridge_WorldHasHulls(qbool client);
qbool Bridge_ServerHasClipNodes(void);
client_t *Bridge_Receiver(int *entity);
int Bridge_MaxClients(void);
const char *Bridge_ForcedGame(void);
qbool Bridge_IsDedicated(void);

// Where the client keeps what it knows about entities. Described again in client.rs.
typedef struct clientview_s
{
	entity_t *entities;
	size_t stride;
	int max_entities;
	int *num_entities;
	unsigned char *active;
	unsigned char *known;
	int *last_known;
	double time;
	int protocol;
	double now;
	mempool_t *pool;
	void **skeletons;
	unsigned int *move_sequence;
	entityframe_database_t **history;
	entityframe4_database_t **history4;
}
clientview_t;

clientview_t Bridge_Entities(void);

// What else the client needs for the protocol of QuakeWorld. Described again in cl_ents_qw.rs.
typedef struct quakeworldview_s
{
	int maxclients;
	int playerentity;
	int modelindex_player;
	unsigned int incoming_sequence;
	unsigned int outgoing_sequence;
	unsigned int *validsequence;
	const unsigned int *deltasequence;
	entityframeqw_database_t **database;
	const vec_t *viewangles;
	vec3_t *punchangle;
	vec3_t *punchvector;
	vec3_t *velocity;
	vec_t *viewzoom;
	float *idealpitch;
	int *weaponframe;
	int *viewheight;
}
quakeworldview_t;

quakeworldview_t Bridge_QuakeWorld(void);

// Where the server keeps what it needs to choose the entities that a client sees. Described
// again in sv_ents.rs.
typedef struct serverview_s
{
	sizebuf_t **message;
	int *client;
	int *viewer;
	int *culled_by_leafs;
	int *culled_by_traces;
	int *visible;
	int *total;
	vec3_t *eyes;
	int *num_eyes;
	unsigned char **leafs;
	const entity_state_t **states;
	unsigned short *shared;
	int *num_entities;
	entity_state_t *entities;
	int *mark;
	const int *marks;
}
serverview_t;

serverview_t Bridge_ServerView(void);
qbool Bridge_AddVisibleLeafs(const vec3_t eye, qbool merge);

// What the renderer knows about the scene. Described again in r_lightning.rs.
typedef struct lightningview_s
{
	model_t *mesh;
	double time;
	vec3_t viewer;
}
lightningview_t;

lightningview_t Bridge_Lightning(void);

// The time of the client, and how the renderer draws now. Described again in r_explosion.rs.
typedef struct explosionview_s
{
	double time;
	float polygonfactor;
	float polygonoffset;
	float colorscale;
	int cullface_back;
}
explosionview_t;

explosionview_t Bridge_Explosions(void);

// From where the scene is seen. Described again in r_sprites.rs, like the next one.
typedef struct spriteview_s
{
	const matrix4x4_t *inverse_matrix;
	const mplane_t *frustum;
	vec3_t origin, forward, left, up;
	float frustum_x, frustum_y;
	int width, height;
	qbool reflection;
}
spriteview_t;

typedef struct spriteentity_s
{
	const matrix4x4_t *matrix;
	const frameblend_t *frameblend;
	model_t *model;
	const float *colormod;
	float scale, alpha;
	int flags;
}
spriteentity_t;

spriteview_t Bridge_SpriteView(void);
spriteentity_t Bridge_SpriteEntity(const entity_render_t *ent);
const rtlight_t *Bridge_CurrentLight(void);
void Bridge_ForgetEntity(void);

// What the renderer knows about the sky. Described again in r_sky.rs.
typedef struct skyview_s
{
	double time;
	skinframe_t *solid;
	skinframe_t *alpha;
	vec3_t viewer;
	float farclip;
	int viewport[4];
	qbool srgb;
}
skyview_t;

skyview_t Bridge_Sky(void);
int Bridge_ArgumentCount(cmd_state_t *cmd);
const char *Bridge_Argument(cmd_state_t *cmd, int arg);

// Where the statistics of the renderer and their graph are. Described again in r_stats.rs.
typedef struct statisticsview_s
{
	int *stats;
	double realtime;
	float quality;
	int status_lines;
	const dp_font_t *font;
	int *graph_length;
	int *graph_current;
	int **graph_data;
	int *graph_min;
	int *graph_max;
	mempool_t *pool;
}
statisticsview_t;

// What is shown with the statistics. Described again in r_stats.rs.
typedef struct sceneview_s
{
	const char *location;
	double time;
	vec3_t viewer;
	vec3_t forward;
	float colorscale;
	int particles;
	const model_t *world;
	const mleaf_t *leaf;
}
sceneview_t;

statisticsview_t Bridge_Statistics(void);
sceneview_t Bridge_StatisticsScene(void);

prvm_prog_t *Bridge_ClientProgram(void)
{
	return CLVM_prog;
}

// Whether traces in the world of the client or the server only know a few sizes of boxes,
// as in Quake's maps. They can't tell how deep something is stuck.
qbool Bridge_WorldHasHulls(qbool client)
{
	const model_t *world = client ? cl.worldmodel : sv.worldmodel;

	return world && world->TraceBox != Mod_CollisionBIH_TraceBox;
}

qbool Bridge_ServerHasClipNodes(void)
{
	return sv.worldmodel && sv.worldmodel->brushq1.numclipnodes;
}

// The client that the server writes entities for. Its entity can be another one than its
// own, when it is watching somebody.
client_t *Bridge_Receiver(int *entity)
{
	*entity = sv.writeentitiestoclient_cliententitynumber;
	return svs.clients + sv.writeentitiestoclient_clientnumber;
}

int Bridge_MaxClients(void)
{
	return svs.maxclients;
}

clientview_t Bridge_Entities(void)
{
	clientview_t view =
	{
		cl.entities, sizeof(entity_t), cl.max_entities, &cl.num_entities, cl.entities_active,
		cl.isquakeentity, &cl.lastquakeentity, cl.mtime[0], cls.protocol,
		cl.time, cls.levelmempool, (void **)&cl.engineskeletonobjects, &cls.servermovesequence,
		&cl.entitydatabase, &cl.entitydatabase4,
	};

	return view;
}

quakeworldview_t Bridge_QuakeWorld(void)
{
	quakeworldview_t view =
	{
		cl.maxclients, cl.playerentity, cl.qw_modelindex_player,
		cls.qw_incoming_sequence, cls.qw_outgoing_sequence, &cl.qw_validsequence, cl.qw_deltasequence,
		&cl.entitydatabaseqw, cl.viewangles, cl.mpunchangle, cl.mpunchvector, cl.mvelocity, cl.mviewzoom,
		&cl.idealpitch, &cl.stats[STAT_WEAPONFRAME], &cl.stats[STAT_VIEWHEIGHT],
	};

	return view;
}

serverview_t Bridge_ServerView(void)
{
	serverview_t view =
	{
		&sv.writeentitiestoclient_msg, &sv.writeentitiestoclient_clientnumber, &sv.writeentitiestoclient_cliententitynumber,
		&sv.writeentitiestoclient_stats_culled_pvs, &sv.writeentitiestoclient_stats_culled_trace,
		&sv.writeentitiestoclient_stats_visibleentities, &sv.writeentitiestoclient_stats_totalentities,
		sv.writeentitiestoclient_eyes, &sv.writeentitiestoclient_numeyes, &sv.writeentitiestoclient_pvs,
		sv.writeentitiestoclient_sendstates, sv.writeentitiestoclient_csqcsendstates,
		&sv.numsendentities, sv.sendentities, &sv.sententitiesmark, sv.sententities,
	};

	return view;
}

// Finds the parts of the server's map that may be visible from a place, or adds them to
// those of other places. Returns whether the map knows that.
qbool Bridge_AddVisibleLeafs(const vec3_t eye, qbool merge)
{
	if (!sv.worldmodel || !sv.worldmodel->brush.FatPVS)
		return false;
	sv.worldmodel->brush.FatPVS(sv.worldmodel, eye, 8, &sv.writeentitiestoclient_pvs, sv_mempool, merge);
	return true;
}

// The game that this build is for, whatever the name of the program is, or null. Can be set
// with CFLAGS_EXTRA='-DFORCEGAME=\"nexuiz\"'.
const char *Bridge_ForcedGame(void)
{
#ifdef FORCEGAME
	return FORCEGAME;
#else
	return NULL;
#endif
}

// Whether this is a server without a player, which has no use for images.
qbool Bridge_IsDedicated(void)
{
	return cls.state == ca_dedicated;
}

// Where effects are added to the scene, its time, and from where it is seen.
lightningview_t Bridge_Lightning(void)
{
	lightningview_t view;

	view.mesh = CL_Mesh_Scene();
	view.time = r_refdef.scene.time;
	VectorCopy(r_refdef.view.origin, view.viewer);
	return view;
}

explosionview_t Bridge_Explosions(void)
{
	explosionview_t view =
	{
		cl.time, r_refdef.polygonfactor, r_refdef.polygonoffset, r_refdef.view.colorscale,
		r_refdef.view.cullface_back,
	};

	return view;
}

spriteview_t Bridge_SpriteView(void)
{
	const r_refdef_view_t *from = &r_refdef.view;
	spriteview_t view;

	view.inverse_matrix = &from->inverse_matrix;
	view.frustum = from->frustum;
	VectorCopy(from->origin, view.origin);
	VectorCopy(from->forward, view.forward);
	VectorCopy(from->left, view.left);
	VectorCopy(from->up, view.up);
	view.frustum_x = from->frustum_x;
	view.frustum_y = from->frustum_y;
	view.width = from->width;
	view.height = from->height;
	view.reflection = r_fb.water.renderingscene;
	return view;
}

spriteentity_t Bridge_SpriteEntity(const entity_render_t *ent)
{
	spriteentity_t entity =
	{
		&ent->matrix, ent->frameblend, ent->model, ent->colormod, ent->scale, ent->alpha, ent->flags,
	};

	return entity;
}

// The light whose effect is drawn now, or null.
const rtlight_t *Bridge_CurrentLight(void)
{
	return rsurface.rtlight;
}

// The next material is for something else, even if it is for the same entity.
void Bridge_ForgetEntity(void)
{
	rsurface.entity = NULL;
}

// Also says whether images are converted to linear brightness.
skyview_t Bridge_Sky(void)
{
	const model_t *world = r_refdef.scene.worldmodel;
	const r_viewport_t *viewport = &r_refdef.view.viewport;
	skyview_t view =
	{
		r_refdef.scene.time, world ? world->brush.solidskyskinframe : NULL, world ? world->brush.alphaskyskinframe : NULL,
		{r_refdef.view.origin[0], r_refdef.view.origin[1], r_refdef.view.origin[2]}, r_refdef.farclip,
		{viewport->x, viewport->y, viewport->width, viewport->height}, vid.sRGB3D,
	};

	return view;
}

// The words of a command. The first one is its name, and those that don't exist are empty.
int Bridge_ArgumentCount(cmd_state_t *cmd)
{
	return Cmd_Argc(cmd);
}

const char *Bridge_Argument(cmd_state_t *cmd, int arg)
{
	return Cmd_Argv(cmd, arg);
}

statisticsview_t Bridge_Statistics(void)
{
	statisticsview_t view =
	{
		r_refdef.stats, host.realtime, r_refdef.view.quality, sb_lines, FONT_DEFAULT,
		&cls.r_speeds_graph_length, &cls.r_speeds_graph_current, &cls.r_speeds_graph_data,
		cls.r_speeds_graph_datamin, cls.r_speeds_graph_datamax, cls.permanentmempool,
	};

	return view;
}

// Has the name of the player's location, and the part of the map that has the viewer.
sceneview_t Bridge_StatisticsScene(void)
{
	model_t *world = r_refdef.scene.worldmodel;
	const cl_locnode_t *location = CL_Locs_FindNearest(cl.movement_origin);
	sceneview_t view;

	view.location = location ? location->name : NULL;
	view.time = cl.time;
	VectorCopy(r_refdef.view.origin, view.viewer);
	VectorCopy(r_refdef.view.forward, view.forward);
	view.colorscale = r_refdef.view.colorscale;
	view.particles = cl.num_particles;
	view.world = world;
	view.leaf = world && world->brush.PointInLeaf ? world->brush.PointInLeaf(world, r_refdef.view.origin) : NULL;
	return view;
}
