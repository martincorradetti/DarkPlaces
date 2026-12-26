// What Rust replacements need from `sv`, `svs` and `cl`, see bridge.c. Server and client
// both have this. cl_ents.c, cl_ents4.c, cl_ents5.c, cl_ents_nq.c, cl_ents_qw.c, phys.c, sv_ents.c and sv_ents_csqc.c use it,
// cl_collision.c for what traces can hit, cl_demo.c for the state of the client, com_game.c for how the engine is built,
// model_sprite.c for whether it is a server,
// model_brush.c for the size of memory, model_shared.c for what is drawn now,
// csprogs.c for what the client's program gets from the client, prvm_edict.c for the settings of a program and for commands,
// cvar.c for the source of a command and for QuakeC programs, r_explosion.c, r_lightning.c, r_sky.c, r_sprites.c and r_stats.c for the scene, and sv_save.c
// for what is saved.

#include "quakedef.h"
#include "sbar.h"

prvm_prog_t *Bridge_ClientProgram(void);
qbool Bridge_WorldHasHulls(qbool client);
qbool Bridge_ServerHasClipNodes(void);
client_t *Bridge_Receiver(int *entity);
int Bridge_MaxClients(void);
prvm_prog_t *Bridge_Programs(int *count);
const char *Bridge_ForcedGame(void);
qbool Bridge_IsDedicated(void);
qbool Bridge_FixesSRGB(void);
int Bridge_MaxTextureSize(void);
size_t Bridge_MemorySize(void *data);
const float *Bridge_LightStyles(void);
unsigned int *Bridge_FrameCounter(void);
qbool Bridge_Is2D(void);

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

// What the engine knows about a QuakeC program. Described again in prvm_edict/loader.rs.
typedef struct loaderview_s
{
	double realtime;
	double frametime;
	cvar_state_t *cvars;
	unsigned int flagsmask;
	const char **menu_extensions;
}
loaderview_t;

loaderview_t Bridge_Loader(const prvm_prog_t *prog);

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

int *Bridge_StatisticsList(void);
statisticsview_t Bridge_Statistics(void);
sceneview_t Bridge_StatisticsScene(void);

// What the server has besides its entities that is saved, or changes when a game is loaded.
// Described again in sv_save.rs.
typedef struct savedserver_s
{
	qbool *active;
	qbool *paused;
	qbool *loadgame;
	double *time;
	const char *map;
	const char *worldname;
	world_t *world;
	char (*lightstyles)[64];
	char (*model_precache)[MAX_QPATH];
	model_t **models;
	char (*sound_precache)[MAX_QPATH];
	float *spawn_parms;
	double realtime;
}
savedserver_t;

// What a source of commands knows about settings. Described again in cvar.rs.
typedef struct settingsview_s
{
	cvar_state_t *settings;
	unsigned int flags;
}
settingsview_t;

// A global variable of a QuakeC program: its type, and where its value is.
typedef struct programfield_s
{
	prvm_prog_t *program;
	int type;
	prvm_vec_t *value;
}
programfield_t;

settingsview_t Bridge_CommandSettings(cmd_state_t *cmd);
qbool Bridge_ServerTellsChanges(void);
const char *Bridge_LoadedProgram(int index);
programfield_t Bridge_ProgramGlobal(int index, int definition);

// What the entities of QuakeC programs depend on.
typedef struct entityview_s
{
	double realtime;
	double time; // in the game of the server
	qbool hasmenu; // whether there is a program for the menu
}
entityview_t;

entityview_t Bridge_EntityView(void);
const char *Bridge_Arguments(cmd_state_t *cmd);

savedserver_t Bridge_SavedServer(void);
prvm_edict_t *Bridge_ActivePlayer(int client);
void Bridge_LeaveGame(void);
void Bridge_JoinGame(void);
void Bridge_UpdateAutoCvars(prvm_prog_t *prog);
void Bridge_CloseSavedGame(qfile_t *file);

// Where the client keeps what its traces can hit. Described again in cl_collision.rs.
typedef struct clientscene_s
{
	prvm_prog_t *prog;
	world_t *world;
	model_t **worldmodel;
	model_t **models;
	model_t **csqc_models;
	entity_t **entities;
	size_t stride;
	size_t render;
	const int *num_entities;
	const int *max_entities;
	unsigned char **active;
	int **brushmodels;
	const int *num_brushmodels;
	scoreboard_t **scores;
	size_t score_stride;
	const int *maxclients;
	const int *playerentity;
	const vec_t *playermins;
	const vec_t *playermaxs;
}
clientscene_t;

const clientscene_t *Bridge_ClientScene(void);

// What the client shares with its QuakeC program. Described again in csprogs.rs.
typedef struct sharedclient_s
{
	const double *time;
	const double *realtime;
	// for each entity of the server the number of the program's, or 0
	unsigned short *numbers;
	const int *playerentity, *viewentity, *realplayerentity;
	const int *maxclients;
	const int *gametype;
	const int *islocalgame;
	const int *intermission;
	const int *health;
	const protocolversion_t *protocol;
	const keydest_t *key_dest;
	const qbool *showscores;
	// what the engine draws itself
	qbool *drawcrosshair, *drawenginesbar;

	// for the global variables of each frame
	const unsigned int *servermovesequence;
	const unsigned int *sequence;
	const int *buttons;
	const float *move;
	const vec_t *viewangles, *punchangle, *punchvector, *velocity;
	const qbool *onground, *inwater;
	vec_t *vieworigin, *csqcangles;
	const vec_t *vieworiginfromengine, *viewanglesfromengine;
	entity_t **entities;
	size_t stride;
	size_t matrix;

	// what is drawn
	entity_render_t **csqcrenderentities;
	entity_render_t ***entitylist;
	int *numentities;
	const int *maxentities;
	int *numlights;
	scoreboard_t **scores;
	size_t score_stride;
	size_t score_colors;
	const int *width, *height;
	r_refdef_view_t *view, *original_view, *main_view;
	size_t view_size;

	// the map
	world_t *world;
	const vec_t *mins, *maxs;
	const char *worldbasename, *worldmessage;
	model_t **worldmodel;
	const char (*sounds)[MAX_QPATH];

	// a line of text that isn't complete
	char *text;
	size_t *text_length;

	// demos, and the program that comes with them
	const qbool *demoplayback, *demorecording;
	unsigned char **program;
	fs_offset_t *program_size;
	fs_offset_t *recorded_size;
	int *recorded_crc;
	size_t private_size;
}
sharedclient_t;

const sharedclient_t *Bridge_SharedClient(void);
qbool Bridge_SoundFromCenter(const model_t *model);

// What the client has besides `cls` for recording and playing demos. The last three are null in
// builds without videos or menus. Described again in cl_demo.rs.
typedef struct demoview_s
{
	cmd_buf_t *commands;
	int *state;
	qbool *restless;
	const double *realtime;
	const qbool *server_active;
	const int *signon;
	int *protocol;
	qbool *paused;
	const vec3_t *viewangles;
	vec3_t *mviewangles;
	const double *time;
	const double *mtime;
	const qbool *loadcsqc;
	cvar_t *capturevideo;
	const cvar_t *capturevideo_stop;
	void (*togglemenu)(int mode);
}
demoview_t;

demoview_t Bridge_Demos(void);

#ifdef CONFIG_VIDEO_CAPTURE
extern cvar_t cl_capturevideo;
extern cvar_t cl_capturevideo_demo_stop;
#endif

demoview_t Bridge_Demos(void)
{
	demoview_t view =
	{
		cmd_local->cbuf, &host.state, &host.restless, &host.realtime, &sv.active, &cls.signon, (int *)&cls.protocol,
		&cls.demopaused, &cl.viewangles, cl.mviewangles, &cl.time, cl.mtime, &cl.loadcsqc,
	};

#ifdef CONFIG_VIDEO_CAPTURE
	view.capturevideo = &cl_capturevideo;
	view.capturevideo_stop = &cl_capturevideo_demo_stop;
#endif
#ifdef CONFIG_MENU
	view.togglemenu = MR_ToggleMenu;
#endif
	return view;
}

extern r_refdef_view_t csqc_original_r_refdef_view;
extern r_refdef_view_t csqc_main_r_refdef_view;

const sharedclient_t *Bridge_SharedClient(void)
{
	static const sharedclient_t shared =
	{
		&cl.time, &host.realtime, cl.csqc_server2csqcentitynumber, &cl.playerentity, &cl.viewentity, &cl.realplayerentity,
		&cl.maxclients, &cl.gametype, &cl.islocalgame, &cl.intermission, &cl.stats[STAT_HEALTH], &cls.protocol, &key_dest,
		&sb_showscores, &cl.csqc_vidvars.drawcrosshair, &cl.csqc_vidvars.drawenginesbar,

		&cls.servermovesequence, &cl.movecmd[0].sequence, &cl.movecmd[0].buttons, &cl.movecmd[0].forwardmove, cl.viewangles,
		cl.punchangle, cl.punchvector, cl.movement_velocity, &cl.onground, &cl.inwater, cl.csqc_vieworigin, cl.csqc_viewangles,
		cl.csqc_vieworiginfromengine, cl.csqc_viewanglesfromengine, &cl.entities, sizeof(entity_t),
		offsetof(entity_t, render.matrix),

		&cl.csqcrenderentities, &r_refdef.scene.entities, &r_refdef.scene.numentities, &r_refdef.scene.maxentities,
		&r_refdef.scene.numlights, &cl.scores, sizeof(scoreboard_t), offsetof(scoreboard_t, colors), &vid.mode.width,
		&vid.mode.height, &r_refdef.view, &csqc_original_r_refdef_view, &csqc_main_r_refdef_view, sizeof(r_refdef_view_t),

		&cl.world, cl.world.mins, cl.world.maxs, cl.worldbasename, cl.worldmessage, &cl.worldmodel,
		(const char (*)[MAX_QPATH])cl.sound_name,

		cl.csqc_printtextbuf, &cl.csqc_printtextbuf_len,

		&cls.demoplayback, &cls.demorecording, &cls.caughtcsprogsdata, &cls.caughtcsprogsdatasize,
		&cls.demo_lastcsprogssize, &cls.demo_lastcsprogscrc, sizeof(edict_engineprivate_t),
	};

	return &shared;
}

// Whether the sounds of an entity with this model come from its middle.
qbool Bridge_SoundFromCenter(const model_t *model)
{
	return model->soundfromcenter != 0;
}

loaderview_t Bridge_Loader(const prvm_prog_t *prog)
{
	loaderview_t view = {0};

	view.realtime = host.realtime;
	view.frametime = prog == SVVM_prog ? sv.frametime : cl.realframetime;
	if (prog->console_cmd)
	{
		view.cvars = prog->console_cmd->cvars;
		view.flagsmask = prog->console_cmd->cvars_flagsmask;
	}
#ifdef CONFIG_MENU
	view.menu_extensions = vm_m_extensions;
#endif
	return view;
}

prvm_prog_t *Bridge_ClientProgram(void)
{
	return CLVM_prog;
}

const clientscene_t *Bridge_ClientScene(void)
{
	static const clientscene_t scene =
	{
		CLVM_prog, &cl.world, &cl.worldmodel, cl.model_precache, cl.csqc_model_precache,
		&cl.entities, sizeof(entity_t), offsetof(entity_t, render), &cl.num_entities, &cl.max_entities,
		&cl.entities_active, &cl.brushmodel_entities, &cl.num_brushmodel_entities,
		&cl.scores, sizeof(scoreboard_t), &cl.maxclients, &cl.playerentity, cl.playerstandmins, cl.playerstandmaxs,
	};

	return &scene;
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

// Whether the engine has to convert colors itself, because the graphics card can't.
qbool Bridge_FixesSRGB(void)
{
	return vid_sRGB.integer && vid_sRGB_fallback.integer && !vid.sRGB3D;
}

// The most pixels on a side of a texture.
int Bridge_MaxTextureSize(void)
{
	return vid.maxtexturesize_2d;
}

// The size of memory from Mem_Alloc.
size_t Bridge_MemorySize(void *data)
{
	return Mem_Size(data);
}

const float *Bridge_LightStyles(void)
{
	return r_refdef.scene.rtlightstylevalue;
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

// The programs of the server, the client and the menu, if there is one.
prvm_prog_t *Bridge_Programs(int *count)
{
	if (count)
		*count = PRVM_PROG_MAX;
	return prvm_prog_list;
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

// Only the list, which gl_rmain_framedata.rs needs often.
int *Bridge_StatisticsList(void)
{
	return r_refdef.stats;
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

savedserver_t Bridge_SavedServer(void)
{
	savedserver_t server =
	{
		&sv.active, &sv.paused, &sv.loadgame, &sv.time, sv.worldbasename, sv.worldname, &sv.world, sv.lightstyles,
		sv.model_precache, sv.models, sv.sound_precache, svs.clients ? svs.clients[0].spawn_parms : NULL, host.realtime,
	};

	return server;
}

// The entity of a player, or null if there is none with this number.
prvm_edict_t *Bridge_ActivePlayer(int client)
{
	return svs.clients[client].active ? svs.clients[client].edict : NULL;
}

// Before a game is loaded. The next demo of the title screen doesn't start either.
void Bridge_LeaveGame(void)
{
	if (host.hook.Disconnect)
		host.hook.Disconnect(false, NULL);
	if (host.hook.ToggleMenu)
		host.hook.ToggleMenu();
	cls.demonum = -1;
}

// Afterwards. A dedicated server has no player to join it.
void Bridge_JoinGame(void)
{
	if (sv.active && host.hook.ConnectLocal)
		host.hook.ConnectLocal();
}

// Gives a program the values of the settings that it knows.
void Bridge_UpdateAutoCvars(prvm_prog_t *prog)
{
	Cvar_UpdateAllAutoCvars(prog->console_cmd->cvars);
}

void Bridge_CloseSavedGame(qfile_t *file)
{
	FS_Close(file);
#ifdef __EMSCRIPTEN__
	js_syncFS(false);
#endif
}

settingsview_t Bridge_CommandSettings(cmd_state_t *cmd)
{
	settingsview_t view = {cmd->cvars, cmd->cvars_flagsmask};

	return view;
}

extern cvar_t sv_disablenotify;

// Whether a server runs that tells the players which settings change.
qbool Bridge_ServerTellsChanges(void)
{
	return sv.active && !sv_disablenotify.integer;
}

// The name of a QuakeC program, or NULL if it isn't loaded.
const char *Bridge_LoadedProgram(int index)
{
	return prvm_prog_list[index].loaded ? prvm_prog_list[index].name : NULL;
}

programfield_t Bridge_ProgramGlobal(int index, int definition)
{
	prvm_prog_t *prog = prvm_prog_list + index;
	const mdef_t *def = prog->globaldefs + definition;
	programfield_t field = {prog, def->type & ~DEF_SAVEGLOBAL, prog->globals.fp + def->ofs};

	return field;
}

entityview_t Bridge_EntityView(void)
{
	entityview_t view = {host.realtime, sv.time, false};

#ifdef CONFIG_MENU
	view.hasmenu = true;
#endif
	return view;
}

// Everything after the name of a command, or NULL.
const char *Bridge_Arguments(cmd_state_t *cmd)
{
	return Cmd_Args(cmd);
}

// for zone.c, which counts what is allocated in each frame
unsigned int *Bridge_FrameCounter(void)
{
	return &host.framecount;
}

// Whether what is drawn now has no depth.
qbool Bridge_Is2D(void)
{
	return r_refdef.draw2dstage != 0;
}
