// What the loader for Quake 3 maps in model_brush.c needs from the rest of the engine, see build.rs.

extern model_t *loadmodel;
extern unsigned char *mod_base;
extern cvar_t mod_bsp_portalize;
extern cvar_t mod_q3bsp_nolightmaps;
extern cvar_t mod_q3bsp_sRGBlightmaps;
extern cvar_t mod_q3bsp_lightmapmergepower;
extern cvar_t mod_q3bsp_lightgrid_texture;
extern cvar_t mod_q3bsp_curves_subdivisions_mintess;
extern cvar_t mod_q3bsp_curves_subdivisions_maxtess;
extern cvar_t mod_q3bsp_curves_subdivisions_maxvertices;
extern cvar_t mod_q3bsp_curves_subdivisions_tolerance;
extern cvar_t r_subdivisions_mintess;
extern cvar_t r_subdivisions_maxtess;
extern cvar_t r_subdivisions_maxvertices;
extern cvar_t r_subdivisions_tolerance;

// The C versions of the other parts.
#undef Mod_BSP_BoxTouchingLeafPVS
#define Mod_BSP_BoxTouchingLeafPVS c_Mod_BSP_BoxTouchingLeafPVS
#undef Mod_BSP_BoxTouchingPVS
#define Mod_BSP_BoxTouchingPVS c_Mod_BSP_BoxTouchingPVS
#undef Mod_BSP_BoxTouchingVisibleLeafs
#define Mod_BSP_BoxTouchingVisibleLeafs c_Mod_BSP_BoxTouchingVisibleLeafs
#undef Mod_BSP_FatPVS
#define Mod_BSP_FatPVS c_Mod_BSP_FatPVS
#undef Mod_BSP_FindBoxClusters
#define Mod_BSP_FindBoxClusters c_Mod_BSP_FindBoxClusters
#undef Mod_BSP_FindNonSolidLocation
#define Mod_BSP_FindNonSolidLocation c_Mod_BSP_FindNonSolidLocation
#undef Mod_BSP_GetPVS
#define Mod_BSP_GetPVS c_Mod_BSP_GetPVS
#undef Mod_BSP_PointInLeaf
#define Mod_BSP_PointInLeaf c_Mod_BSP_PointInLeaf
#undef Mod_Q3BSP_LightPoint
#define Mod_Q3BSP_LightPoint c_Mod_Q3BSP_LightPoint
#undef Mod_Q3BSP_TraceLineOfSight
#define Mod_Q3BSP_TraceLineOfSight c_Mod_Q3BSP_TraceLineOfSight
#undef Mod_CollisionBIH_PointSuperContents
#define Mod_CollisionBIH_PointSuperContents c_Mod_CollisionBIH_PointSuperContents
#undef Mod_CollisionBIH_TraceBox
#define Mod_CollisionBIH_TraceBox c_Mod_CollisionBIH_TraceBox
#undef Mod_CollisionBIH_TraceBrush
#define Mod_CollisionBIH_TraceBrush c_Mod_CollisionBIH_TraceBrush
#undef Mod_CollisionBIH_TraceLine
#define Mod_CollisionBIH_TraceLine c_Mod_CollisionBIH_TraceLine
#undef Mod_CollisionBIH_TracePoint
#define Mod_CollisionBIH_TracePoint c_Mod_CollisionBIH_TracePoint
#undef Mod_MakeCollisionBIH
#define Mod_MakeCollisionBIH c_Mod_MakeCollisionBIH
#undef Mod_BSP_LoadNodes_RecursiveSetParent
#define Mod_BSP_LoadNodes_RecursiveSetParent c_Mod_BSP_LoadNodes_RecursiveSetParent
#undef Mod_BSP_MakePortals
#define Mod_BSP_MakePortals c_Mod_BSP_MakePortals
#undef Mod_AllocSurfMesh
#define Mod_AllocSurfMesh c_Mod_AllocSurfMesh
#undef Mod_BuildTextureVectorsFromNormals
#define Mod_BuildTextureVectorsFromNormals c_Mod_BuildTextureVectorsFromNormals
#undef Mod_BuildVBOs
#define Mod_BuildVBOs c_Mod_BuildVBOs
#undef Mod_MakeSortedSurfaces
#define Mod_MakeSortedSurfaces c_Mod_MakeSortedSurfaces
#undef Mod_RemoveDegenerateTriangles
#define Mod_RemoveDegenerateTriangles c_Mod_RemoveDegenerateTriangles
#undef Mod_SetDrawSkyAndWater
#define Mod_SetDrawSkyAndWater c_Mod_SetDrawSkyAndWater
#undef Mod_SnapVertices
#define Mod_SnapVertices c_Mod_SnapVertices
int Mod_BSP_BoxTouchingLeafPVS(model_t *model, const unsigned char *pvs, const vec3_t mins, const vec3_t maxs);
int Mod_BSP_BoxTouchingPVS(model_t *model, const unsigned char *pvs, const vec3_t mins, const vec3_t maxs);
int Mod_BSP_BoxTouchingVisibleLeafs(model_t *model, const unsigned char *visibleleafs, const vec3_t mins, const vec3_t maxs);
size_t Mod_BSP_FatPVS(model_t *model, const vec3_t org, vec_t radius, unsigned char **pvsbuffer, mempool_t *pool, qbool merge);
int Mod_BSP_FindBoxClusters(model_t *model, const vec3_t mins, const vec3_t maxs, int maxclusters, int *clusterlist);
void Mod_BSP_FindNonSolidLocation(model_t *model, const vec3_t in, vec3_t out, float radius);
unsigned char *Mod_BSP_GetPVS(model_t *model, const vec3_t p);
mleaf_t *Mod_BSP_PointInLeaf(model_t *model, const vec3_t p);
void Mod_Q3BSP_LightPoint(model_t *model, const vec3_t p, vec3_t ambientcolor, vec3_t diffusecolor, vec3_t diffusenormal);
qbool Mod_Q3BSP_TraceLineOfSight(struct model_s *model, const vec3_t start, const vec3_t end, const vec3_t acceptmins, const vec3_t acceptmaxs);
int Mod_CollisionBIH_PointSuperContents(struct model_s *model, int frame, const vec3_t point);
void Mod_CollisionBIH_TraceBox(model_t *model, const frameblend_t *frameblend, const skeleton_t *skeleton, trace_t *trace, const vec3_t start, const vec3_t boxmins, const vec3_t boxmaxs, const vec3_t end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask);
void Mod_CollisionBIH_TraceBrush(model_t *model, const frameblend_t *frameblend, const skeleton_t *skeleton, trace_t *trace, colbrushf_t *thisbrush_start, colbrushf_t *thisbrush_end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask);
void Mod_CollisionBIH_TraceLine(model_t *model, const frameblend_t *frameblend, const skeleton_t *skeleton, trace_t *trace, const vec3_t start, const vec3_t end, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask);
void Mod_CollisionBIH_TracePoint(model_t *model, const frameblend_t *frameblend, const skeleton_t *skeleton, trace_t *trace, const vec3_t start, int hitsupercontentsmask, int skipsupercontentsmask, int skipmaterialflagsmask);
bih_t *Mod_MakeCollisionBIH(model_t *model, qbool userendersurfaces, bih_t *out);
void Mod_BSP_LoadNodes_RecursiveSetParent(mnode_t *node, mnode_t *parent);
void Mod_BSP_MakePortals(void);
void Mod_AllocSurfMesh(struct mempool_s *mempool, int numvertices, int numtriangles, qbool lightmapoffsets, qbool vertexcolors);
void Mod_BuildTextureVectorsFromNormals(int firstvertex, int numvertices, int numtriangles, const float *vertex3f, const float *texcoord2f, const float *normal3f, const int *elements, float *svector3f, float *tvector3f, qbool areaweighting);
void Mod_BuildVBOs(void);
void Mod_MakeSortedSurfaces(model_t *mod);
int Mod_RemoveDegenerateTriangles(int numtriangles, const int *inelement3i, int *outelement3i, const float *vertex3f);
void Mod_SetDrawSkyAndWater(model_t* mod);
void Mod_SnapVertices(int numcomponents, int numvertices, float *vertices, float snap);
