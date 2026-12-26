// What the functions for materials in model_shared.c need from the rest of the engine, see build.rs.
// The headers have the rest of it, and engine.c.

extern model_t *loadmodel;
extern cvar_t mod_noshader_default_offsetmapping;
extern cvar_t mod_q3shader_default_offsetmapping;
extern cvar_t mod_q3shader_default_offsetmapping_scale;
extern cvar_t mod_q3shader_default_offsetmapping_bias;
extern cvar_t mod_q3shader_default_polygonoffset;
extern cvar_t mod_q3shader_default_polygonfactor;
extern cvar_t mod_q3shader_default_refractive_index;
extern cvar_t mod_q3shader_force_addalpha;
extern cvar_t mod_q3shader_force_terrain_alphaflag;

// All materials are in this pool, which is counted.
#undef Mem_AllocPool
#undef Mem_FreePool
#define Mem_AllocPool(name, flags, parent) oracle_loader_pool(0)
#define Mem_FreePool(pool) oracle_free_materials(pool)
mempool_t *oracle_loader_pool(int version);
void oracle_free_materials(mempool_t **pool);
