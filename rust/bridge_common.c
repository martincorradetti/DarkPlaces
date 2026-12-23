// What Rust replacements need from `sv`, `svs` and `cl`, see bridge.c. Server and client
// both have this. cl_ents.c, cl_ents4.c, cl_ents5.c, cl_ents_nq.c, phys.c and sv_ents_csqc.c use it, and
// com_game.c for how the engine is built.

#include "quakedef.h"

prvm_prog_t *Bridge_ClientProgram(void);
qbool Bridge_WorldHasHulls(qbool client);
qbool Bridge_ServerHasClipNodes(void);
client_t *Bridge_Receiver(int *entity);
int Bridge_MaxClients(void);
const char *Bridge_ForcedGame(void);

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
