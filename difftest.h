/*
Support for comparing two builds of the engine, see rust/difftest/README.md.
Everything here does nothing unless one of its command line options is given.
This program is free software under the GPL, version 2 or later, see COPYING.
*/

#ifndef DIFFTEST_H
#define DIFFTEST_H

#include "qtypes.h"
#include "collision.h"

struct prvm_edict_s;

typedef enum difftest_side_e
{
	DIFFTEST_SERVER,
	DIFFTEST_CLIENT
}
difftest_side_t;

typedef struct difftest_s
{
	/// the clock only advances between frames, by the same amount each time
	qbool fixedclock;
	double clock;
	/// traces are being written to the state file
	qbool state;
	/// demos get the client's messages, where the original code writes the wrong buffer
	qbool recordinput;
}
difftest_t;
extern difftest_t difftest;

/// Reads the command line. Call before the first use of the clock.
void Difftest_Init(void);
/// Call before and after Host_Frame.
void Difftest_FrameBegin(void);
void Difftest_FrameEnd(void);
void Difftest_Shutdown(void);

/// Feeds the input recorded in a demo to the server, in place of a network client.
void Difftest_ReplayInput(void);

/// Write what changed since the last call.
void Difftest_ServerState(void);
void Difftest_ClientState(void);

void Difftest_WriteTrace(difftest_side_t side, const trace_t *trace, const vec3_t start, const vec3_t mins, const vec3_t maxs, const vec3_t end, int type, struct prvm_edict_s *passedict, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask, float extend);

#endif
