// What the Rust replacement of phys.c needs from `sv` and `cl`, see bridge.c. Server and
// client both have this.

#include "quakedef.h"

prvm_prog_t *Bridge_ClientProgram(void);
qbool Bridge_WorldHasHulls(qbool client);
qbool Bridge_ServerHasClipNodes(void);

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
