//! Compiles the original C files under different symbol names, so that a test
//! can call the C and the Rust version of a function side by side.

use std::path::Path;

/// Each migrated C file with the symbols it exports.
const FILES: &[(&str, &[&str])] = &[
    ("bih.c", &["BIH_Build", "BIH_GetTriangleListForBox"]),
    ("cap_avi.c", &["SCR_CaptureVideo_Avi_BeginVideo"]),
    (
        "cap_ogg.c",
        &[
            "SCR_CaptureVideo_Ogg_Available",
            "SCR_CaptureVideo_Ogg_BeginVideo",
            "SCR_CaptureVideo_Ogg_CloseDLL",
            "SCR_CaptureVideo_Ogg_Init",
            "mapping",
        ],
    ),
    (
        "cd_shared.c",
        &[
            "CDAudio_GetPosition",
            "CDAudio_Init",
            "CDAudio_Pause",
            "CDAudio_Play",
            "CDAudio_Resume",
            "CDAudio_Shutdown",
            "CDAudio_Startup",
            "CDAudio_Stop",
            "CDAudio_Update",
            "cdaudioinitialized",
        ],
    ),
    (
        "cl_collision.c",
        &[
            "CL_SelectTraceLine",
            "CL_FindNonSolidLocation",
            "CL_GetModelByIndex",
            "CL_GetModelFromEdict",
            "CL_LinkEdict",
            "CL_GenericHitSuperContentsMask",
            "CL_TracePoint",
            "CL_TraceLine",
            "CL_TraceBox",
            "CL_Cache_TraceLineSurfaces",
        ],
    ),
    (
        "cl_demo.c",
        &[
            "CL_CutDemo",
            "CL_Demo_Init",
            "CL_NextDemo",
            "CL_PasteDemo",
            "CL_PlayDemo",
            "CL_PlayDemo_f",
            "CL_ReadDemoMessage",
            "CL_Record_f",
            "CL_StopPlayback",
            "CL_Stop_f",
            "CL_TimeDemo_f",
            "CL_WriteDemoMessage",
        ],
    ),
    (
        "cl_ents.c",
        &[
            "EntityState_ReadExtendBits",
            "EntityState_ReadFields",
            "EntityFrame_AddFrame_Client",
            "EntityFrame_CL_ReadFrame",
            "EntityFrame_MostRecentlyRecievedFrameNum",
        ],
    ),
    ("cl_ents4.c", &["EntityFrame4_CL_ReadFrame"]),
    ("cl_ents5.c", &["EntityFrame5_CL_ReadFrame"]),
    (
        "cl_ents_nq.c",
        &[
            "EntityFrameQuake_ReadEntity",
            "EntityFrameQuake_ISeeDeadEntities",
        ],
    ),
    (
        "cl_ents_qw.c",
        &[
            "EntityStateQW_ReadPlayerUpdate",
            "EntityFrameQW_AllocDatabase",
            "EntityFrameQW_FreeDatabase",
            "EntityFrameQW_CL_ReadFrame",
        ],
    ),
    (
        "collision.c",
        &[
            "Collision_Init",
            "Collision_Cache_Reset",
            "Collision_Cache_Init",
            "Collision_Cache_NewFrame",
            "Collision_CalcPlanesForTriangleBrushFloat",
            "Collision_NewBrushFromPlanes",
            "Collision_TraceBrushBrushFloat",
            "Collision_TraceBrushTriangleMeshFloat",
            "Collision_TraceLineBrushFloat",
            "Collision_TraceLineTriangleMeshFloat",
            "Collision_TracePointBrushFloat",
            "Collision_PointInsideBrushFloat",
            "Collision_BrushForBox",
            "Collision_BoundingBoxOfBrushTraceSegment",
            "Collision_ClipTrace_Line_Sphere",
            "Collision_TraceLineTriangleFloat",
            "Collision_TraceBrushTriangleFloat",
            "Collision_ClipToGenericEntity",
            "Collision_ClipLineToGenericEntity",
            "Collision_ClipPointToGenericEntity",
            "Collision_ClipToWorld",
            "Collision_ClipLineToWorld",
            "Collision_ClipPointToWorld",
            "Collision_Cache_ClipLineToGenericEntitySurfaces",
            "Collision_Cache_ClipLineToWorldSurfaces",
            "Collision_CombineTraces",
            "collision_impactnudge",
            "collision_extendmovelength",
            "collision_extendtraceboxlength",
            "collision_extendtracelinelength",
            "collision_debug_tracelineasbox",
            "collision_cache",
            "collision_triangle_bevelsides",
            "collision_triangle_axialsides",
            "collision_bih_fullrecursion",
        ],
    ),
    (
        "com_crc16.c",
        &[
            "CRC_Block",
            "CRC_Block_CaseInsensitive",
            "COM_BlockSequenceCRCByteQW",
        ],
    ),
    (
        "com_ents.c",
        &[
            "EntityFrame_AllocDatabase",
            "EntityFrame_FreeDatabase",
            "EntityFrame_ClearDatabase",
            "EntityFrame_Clear",
            "EntityFrame_AckFrame",
            "EntityFrame_FetchFrame",
        ],
    ),
    (
        "com_ents4.c",
        &[
            "EntityFrame4_AllocDatabase",
            "EntityFrame4_FreeDatabase",
            "EntityFrame4_ResetDatabase",
            "EntityFrame4_GetReferenceEntity",
            "EntityFrame4_AddCommitEntity",
            "EntityFrame4_AckFrame",
        ],
    ),
    (
        "com_game.c",
        &[
            "gamemode",
            "gamename",
            "gamenetworkfiltername",
            "gamedirname1",
            "gamedirname2",
            "gamescreenshotname",
            "gameuserdirname",
            "com_modname",
            "com_startupgamemode",
            "com_startupgamegroup",
            "COM_InitGameType",
            "COM_ChangeGameTypeForGameDirs",
        ],
    ),
    (
        "com_infostring.c",
        &[
            "InfoString_GetValue",
            "InfoString_SetValue",
            "InfoString_Print",
        ],
    ),
    (
        "com_msg.c",
        &[
            "BuffBigFloat",
            "BuffBigLong",
            "BuffBigShort",
            "StoreBigLong",
            "StoreBigShort",
            "BuffLittleFloat",
            "BuffLittleLong",
            "BuffLittleShort",
            "StoreLittleLong",
            "StoreLittleShort",
            "MSG_WriteChar",
            "MSG_WriteByte",
            "MSG_WriteShort",
            "MSG_WriteLong",
            "MSG_WriteFloat",
            "MSG_WriteString",
            "MSG_WriteUnterminatedString",
            "MSG_WriteCoord13i",
            "MSG_WriteCoord16i",
            "MSG_WriteCoord32f",
            "MSG_WriteCoord",
            "MSG_WriteVector",
            "MSG_WriteAngle8i",
            "MSG_WriteAngle16i",
            "MSG_WriteAngle32f",
            "MSG_WriteAngle",
            "MSG_InitReadBuffer",
            "MSG_BeginReading",
            "MSG_ReadLittleShort",
            "MSG_ReadLittleLong",
            "MSG_ReadLittleFloat",
            "MSG_ReadBigShort",
            "MSG_ReadBigLong",
            "MSG_ReadBigFloat",
            "MSG_ReadString",
            "MSG_ReadString_len",
            "MSG_ReadBytes",
            "MSG_ReadCoord13i",
            "MSG_ReadCoord16i",
            "MSG_ReadCoord32f",
            "MSG_ReadCoord",
            "MSG_ReadVector",
            "MSG_ReadAngle8i",
            "MSG_ReadAngle16i",
            "MSG_ReadAngle32f",
            "MSG_ReadAngle",
        ],
    ),
    (
        "csprogs.c",
        &[
            "CL_VM_PreventInformationLeaks",
            "cl_reqfields",
            "cl_reqglobals",
            "CL_VM_UpdateDmgGlobals",
            "CSQC_UpdateNetworkTimes",
            "CSQC_Predraw",
            "CSQC_Think",
            "CSQC_AddRenderEdict",
            "CL_VM_InputEvent",
            "CL_VM_UpdateView",
            "CL_VM_DrawHud",
            "CL_VM_ConsoleCommand",
            "CL_VM_Parse_TempEntity",
            "CL_VM_Parse_StuffCmd",
            "CSQC_AddPrintText",
            "CL_VM_Parse_CenterPrint",
            "CL_VM_UpdateIntermissionState",
            "CL_VM_UpdateShowingScoresState",
            "CL_VM_Event_Sound",
            "CSQC_ReadEntities",
            "MakeDownloadPacket",
            "CL_VM_Init",
            "CL_VM_ShutDown",
            "CL_VM_GetEntitySoundOrigin",
            "CL_VM_TransformView",
            "CL_VM_GetViewEntity",
        ],
    ),
    (
        "curves.c",
        &[
            "Q3PatchDimForTess",
            "Q3PatchTesselateFloat",
            "Q3PatchTesselationOnX",
            "Q3PatchTesselationOnY",
            "Q3PatchTriangleElements",
            "Q3PatchAdjustTesselation",
        ],
    ),
    (
        "cvar.c",
        &[
            "cvar_dummy_description",
            "cvars_all",
            "cvars_null",
            "Cvar_FindVar",
            "Cvar_FindVarAfter",
            "Cvar_VariableValueOr",
            "Cvar_VariableValue",
            "Cvar_VariableStringOr",
            "Cvar_VariableString",
            "Cvar_VariableDefString",
            "Cvar_VariableDescription",
            "Cvar_CompleteVariable",
            "Cvar_CompleteCountPossible",
            "Cvar_CompleteBuildList",
            "Cvar_PrintHelp",
            "Cvar_CompleteCvarPrint",
            "Cvar_Set",
            "Cvar_SetValue",
            "Cvar_RegisterCallback",
            "Cvar_RegisterVirtual",
            "Cvar_Get",
            "Cvar_Readonly",
            "Cvar_Command",
            "Cvar_UnlockDefaults",
            "Cvar_LockDefaults_f",
            "Cvar_SaveInitState",
            "Cvar_RestoreInitState",
            "Cvar_ResetToDefaults_All_f",
            "Cvar_ResetToDefaults_NoSaveOnly_f",
            "Cvar_ResetToDefaults_SaveOnly_f",
            "Cvar_WriteVariables",
            "Cvar_List_f",
            "Cvar_Set_f",
            "Cvar_SetA_f",
            "Cvar_Del_f",
        ],
    ),
    (
        "dpvsimpledecode.c",
        &[
            "dpvsimpledecode_open",
            "dpvsimpledecode_close",
            "dpvsimpledecode_error",
            "dpvsimpledecode_getwidth",
            "dpvsimpledecode_getheight",
            "dpvsimpledecode_getframerate",
            "dpvsimpledecode_getaspectratio",
            "dpvsimpledecode_video",
        ],
    ),
    (
        "filematch.c",
        &[
            "matchpattern",
            "matchpattern_with_separator",
            "stringlistinit",
            "stringlistfreecontents",
            "stringlistappend",
            "stringlistsort",
            "listdirectory",
        ],
    ),
    (
        "fractalnoise.c",
        &["fractalnoise", "fractalnoisequick", "noise4f"],
    ),
    ("hmac.c", &["hmac"]),
    (
        "image.c",
        &[
            "image_width",
            "image_height",
            "imageformats_tenebrae",
            "imageformats_dq",
            "imageformats_textures",
            "imageformats_gfx",
            "imageformats_other",
            "fixtransparentpixels",
            "Image_CopyMux",
            "Image_GammaRemapRGB",
            "Image_Copy8bitBGRA",
            "LoadPCX_QWSkin",
            "LoadPCX_PaletteOnly",
            "LoadTGA_BGRA",
            "LoadWAL_GetMetadata",
            "Image_StripImageExtension",
            "Image_MakeLinearColorsFromsRGB",
            "Image_MakesRGBColorsFromLinear_Lightmap",
            "loadimagepixelsbgra",
            "Image_GetStockPicSize",
            "loadtextureimage",
            "Image_FixTransparentPixels_f",
            "Image_WriteTGABGR_preflipped",
            "Image_WriteTGABGRA",
            "Image_Resample32",
            "Image_MipReduce32",
            "Image_HeightmapToNormalmap_BGRA",
            "Image_GenerateNoTexture",
        ],
    ),
    (
        "mathlib.c",
        &[
            "VectorVectors",
            "CeilPowerOf2",
            "PlaneClassify",
            "BoxOnPlaneSide",
            "AngleVectors",
            "AngleVectorsFLU",
            "AngleVectorsDuke3DFLU",
            "AnglesFromVectors",
            "VectorNormalizeLength",
            "R_ConcatTransforms",
            "Mathlib_Init",
            "Matrix4x4_Print",
            "Math_atov",
            "BoxFromPoints",
            "LoopingFrameNumberFromDouble",
            "Math_RandomSeed_FromInts",
            "Math_randomf",
            "Math_crandomf",
            "vec3_origin",
            "ixtable",
            "m_bytenormals",
        ],
    ),
    (
        "matrixlib.c",
        &[
            "identitymatrix",
            "Matrix4x4_Abs",
            "Matrix4x4_Accumulate",
            "Matrix4x4_AdjustOrigin",
            "Matrix4x4_Blend",
            "Matrix4x4_Clear",
            "Matrix4x4_Concat",
            "Matrix4x4_ConcatRotate",
            "Matrix4x4_ConcatScale",
            "Matrix4x4_ConcatScale3",
            "Matrix4x4_ConcatTranslate",
            "Matrix4x4_Copy",
            "Matrix4x4_CopyRotateOnly",
            "Matrix4x4_CopyTranslateOnly",
            "Matrix4x4_CreateFromQuakeEntity",
            "Matrix4x4_CreateIdentity",
            "Matrix4x4_CreateRotate",
            "Matrix4x4_CreateScale",
            "Matrix4x4_CreateScale3",
            "Matrix4x4_CreateTranslate",
            "Matrix4x4_FromArray12FloatD3D",
            "Matrix4x4_FromArray12FloatGL",
            "Matrix4x4_FromArrayDoubleD3D",
            "Matrix4x4_FromArrayDoubleGL",
            "Matrix4x4_FromArrayFloatD3D",
            "Matrix4x4_FromArrayFloatGL",
            "Matrix4x4_FromBonePose7s",
            "Matrix4x4_FromDoom3Joint",
            "Matrix4x4_FromOriginQuat",
            "Matrix4x4_FromVectors",
            "Matrix4x4_Interpolate",
            "Matrix4x4_Invert_Full",
            "Matrix4x4_Invert_Simple",
            "Matrix4x4_Normalize",
            "Matrix4x4_Normalize3",
            "Matrix4x4_OriginFromMatrix",
            "Matrix4x4_QuakeToDuke3D",
            "Matrix4x4_Reflect",
            "Matrix4x4_Scale",
            "Matrix4x4_ScaleFromMatrix",
            "Matrix4x4_SetOrigin",
            "Matrix4x4_SimpleUntransform",
            "Matrix4x4_ToArray12FloatD3D",
            "Matrix4x4_ToArray12FloatGL",
            "Matrix4x4_ToArrayDoubleD3D",
            "Matrix4x4_ToArrayDoubleGL",
            "Matrix4x4_ToArrayFloatD3D",
            "Matrix4x4_ToArrayFloatGL",
            "Matrix4x4_ToBonePose7s",
            "Matrix4x4_ToOrigin3Quat4Float",
            "Matrix4x4_ToVectors",
            "Matrix4x4_Transform",
            "Matrix4x4_Transform3x3",
            "Matrix4x4_Transform4",
            "Matrix4x4_TransformPositivePlane",
            "Matrix4x4_TransformStandardPlane",
            "Matrix4x4_Transpose",
        ],
    ),
    (
        "mdfour.c",
        &["mdfour", "Com_BlockChecksum", "Com_BlockFullChecksum"],
    ),
    (
        "meshqueue.c",
        &[
            "R_MeshQueue_BeginScene",
            "R_MeshQueue_AddTransparent",
            "R_MeshQueue_RenderTransparent",
        ],
    ),
    (
        "mod_skeletal_animatevertices_generic.c",
        &["Mod_Skeletal_AnimateVertices_Generic"],
    ),
    (
        "mod_skeletal_animatevertices_sse.c",
        &["Mod_Skeletal_AnimateVertices_SSE"],
    ),
    (
        "model_alias.c",
        &[
            "mod_md3_sin",
            "r_skeletal_debugbone",
            "r_skeletal_debugbonecomponent",
            "r_skeletal_debugbonevalue",
            "r_skeletal_debugtranslatex",
            "r_skeletal_debugtranslatey",
            "r_skeletal_debugtranslatez",
            "r_skeletal_use_sse",
            "mod_alias_supporttagscale",
            "mod_alias_force_animated",
            "Mod_AliasInit",
            "Mod_Skeletal_FreeBuffers",
            "Mod_Skeletal_AnimateVertices_AllocBuffers",
            "Mod_Skeletal_BuildTransforms",
            "Mod_Alias_GetTagMatrix",
            "Mod_Alias_GetExtendedTagInfoForIndex",
            "Mod_Alias_GetTagIndexForName",
            "Mod_BuildAliasSkinsFromSkinFiles",
            "Mod_IDP0_Load",
            "Mod_IDP2_Load",
            "Mod_IDP3_Load",
            "Mod_ZYMOTICMODEL_Load",
            "Mod_DARKPLACESMODEL_Load",
            "Mod_PSKMODEL_Load",
            "Mod_INTERQUAKEMODEL_Load",
        ],
    ),
    (
        "model_sprite.c",
        &[
            "r_mipsprites",
            "r_labelsprites_scale",
            "r_labelsprites_roundtopixels",
            "r_overheadsprites_perspective",
            "r_overheadsprites_pushback",
            "r_overheadsprites_scalex",
            "r_overheadsprites_scaley",
            "r_track_sprites",
            "r_track_sprites_flags",
            "r_track_sprites_scalew",
            "r_track_sprites_scaleh",
            "Mod_SpriteInit",
            "Mod_IDSP_Load",
            "Mod_IDS2_Load",
        ],
    ),
    (
        "palette.c",
        &[
            "r_colormap_palette",
            "palette_rgb",
            "palette_rgb_pantscolormap",
            "palette_rgb_shirtcolormap",
            "palette_rgb_pantsscoreboard",
            "palette_rgb_shirtscoreboard",
            "palette_bgra_complete",
            "palette_bgra_font",
            "palette_bgra_alpha",
            "palette_bgra_nocolormap",
            "palette_bgra_nocolormapnofullbrights",
            "palette_bgra_nofullbrights",
            "palette_bgra_nofullbrights_transparent",
            "palette_bgra_onlyfullbrights",
            "palette_bgra_onlyfullbrights_transparent",
            "palette_bgra_pantsaswhite",
            "palette_bgra_shirtaswhite",
            "palette_bgra_transparent",
            "palette_bgra_embeddedpic",
            "palette_featureflags",
            "q2palette_bgra_complete",
            "BuildGammaTable8",
            "BuildGammaTable16",
            "Palette_Init",
        ],
    ),
    (
        "phys.c",
        &[
            "PHYS_TestEntityPosition",
            "PHYS_UnstickEntityReturnOffset",
            "PHYS_NudgeOutOfSolid",
        ],
    ),
    (
        "polygon.c",
        &[
            "PolygonF_QuadForPlane",
            "PolygonD_QuadForPlane",
            "PolygonF_Clip",
            "PolygonD_Clip",
            "PolygonF_Divide",
            "PolygonD_Divide",
        ],
    ),
    (
        "portals.c",
        &[
            "Portal_CheckPolygon",
            "Portal_CheckBox",
            "Portal_Visibility",
        ],
    ),
    (
        "protocol.c",
        &[
            "defaultstate",
            "protocolversioninfo",
            "Protocol_EnumForName",
            "Protocol_NameForEnum",
            "Protocol_EnumForNumber",
            "Protocol_NumberForEnum",
            "Protocol_Names",
            "Protocol_UpdateClientStats",
            "Protocol_WriteStatsReliable",
        ],
    ),
    (
        "prvm_edict.c",
        &[
            "PRVM_EDICT_NUM_ERROR",
            "PRVM_GarbageCollection",
            "PRVM_Init",
            "PRVM_LeakTest",
            "PRVM_MEM_IncreaseEdicts",
            "PRVM_Prog_Init",
            "PRVM_Prog_Load",
            "PRVM_Prog_Reset",
            "prvm_badvalue",
            "prvm_prog_list",
            "prvm_runawaycheck",
            "prvm_type_size",
            "prvm_language",
            "prvm_traceqc",
            "prvm_statementprofiling",
            "prvm_timeprofiling",
            "prvm_coverage",
            "prvm_backtraceforwarnings",
            "prvm_leaktest",
            "prvm_leaktest_follow_targetname",
            "prvm_leaktest_ignore_classnames",
            "prvm_errordump",
            "prvm_breakpointdump",
            "prvm_reuseedicts_startuptime",
            "prvm_reuseedicts_neverinsameframe",
            "prvm_garbagecollection_enable",
            "prvm_garbagecollection_notify",
            "prvm_garbagecollection_scan_limit",
            "prvm_garbagecollection_strings",
            "prvm_stringdebug",
            "sv_entfields_noescapes",
            "prvm_gameplayfix_div0is0",
            "PRVM_AllocationOrigin",
            "PRVM_Breakpoint",
            "PRVM_Breakpoint_f",
            "PRVM_ED_Alloc",
            "PRVM_ED_CallPostspawnFunction",
            "PRVM_ED_CallPrespawnFunction",
            "PRVM_ED_CallSpawnFunction",
            "PRVM_ED_CanAlloc",
            "PRVM_ED_ClearEdict",
            "PRVM_ED_Count_f",
            "PRVM_ED_EdictGet_f",
            "PRVM_ED_EdictSet_f",
            "PRVM_ED_FieldAtOfs",
            "PRVM_ED_FindField",
            "PRVM_ED_FindFieldOffset",
            "PRVM_ED_FindFunction",
            "PRVM_ED_FindFunctionOffset",
            "PRVM_ED_FindGlobal",
            "PRVM_ED_FindGlobalEval",
            "PRVM_ED_FindGlobalOffset",
            "PRVM_ED_Free",
            "PRVM_ED_GlobalGet_f",
            "PRVM_ED_LoadFromFile",
            "PRVM_ED_ParseEdict",
            "PRVM_ED_ParseEpair",
            "PRVM_ED_ParseGlobals",
            "PRVM_ED_Print",
            "PRVM_ED_PrintEdict_f",
            "PRVM_ED_PrintEdicts_f",
            "PRVM_ED_PrintNum",
            "PRVM_ED_Write",
            "PRVM_ED_WriteGlobals",
            "PRVM_EdictWatchpoint_f",
            "PRVM_Fields_f",
            "PRVM_FriendlyProgFromString",
            "PRVM_GameCommand_Client_f",
            "PRVM_GameCommand_Menu_f",
            "PRVM_GameCommand_Server_f",
            "PRVM_GlobalSet_f",
            "PRVM_GlobalString",
            "PRVM_GlobalStringNoContents",
            "PRVM_GlobalWatchpoint_f",
            "PRVM_Global_f",
            "PRVM_Globals_f",
            "PRVM_ProgFromString",
            "PRVM_UglyValueString",
            "PRVM_UpdateBreakpoints",
            "PRVM_Watchpoint",
            "PRVM_AllocString",
            "PRVM_ChangeEngineString",
            "PRVM_FreeString",
            "PRVM_GetString",
            "PRVM_SetEngineString",
            "PRVM_SetTempString",
        ],
    ),
    (
        "prvm_exec.c",
        &[
            "PRVM_PrintFunctionStatements",
            "PRVM_PrintFunction_f",
            "PRVM_StackTrace",
            "PRVM_ShortStackTrace",
            "PRVM_Profile",
            "PRVM_CallProfile_f",
            "PRVM_Profile_f",
            "PRVM_ChildProfile_f",
            "PRVM_PrintState",
            "PRVM_Crash",
            "PRVM_Init_Exec",
            "PRVM_ExplicitCoverageEvent",
            "MVM_ExecuteProgram",
            "CLVM_ExecuteProgram",
            "SVVM_ExecuteProgram",
        ],
    ),
    (
        "r_explosion.c",
        &[
            "r_explosionclip",
            "r_drawexplosions",
            "R_Explosion_Init",
            "R_NewExplosion",
            "R_DrawExplosions",
        ],
    ),
    (
        "r_lightning.c",
        &[
            "r_lightningbeam_thickness",
            "r_lightningbeam_scroll",
            "r_lightningbeam_repeatdistance",
            "r_lightningbeam_color_red",
            "r_lightningbeam_color_green",
            "r_lightningbeam_color_blue",
            "r_lightningbeam_qmbtexture",
            "R_LightningBeams_Init",
            "CL_Beam_AddPolygons",
        ],
    ),
    (
        "r_modules.c",
        &[
            "rendermodule",
            "R_Modules_Init",
            "R_RegisterModule",
            "R_Modules_Start",
            "R_Modules_Shutdown",
            "R_Modules_Restart_f",
            "R_Modules_NewMap",
            "R_Modules_DeviceLost",
            "R_Modules_DeviceRestored",
        ],
    ),
    ("r_sprites.c", &["R_Model_Sprite_Draw"]),
    (
        "r_sky.c",
        &[
            "r_sky",
            "r_skyscroll1",
            "r_skyscroll2",
            "r_sky_scissor",
            "skyrenderlater",
            "skyrendermasked",
            "skyscissor",
            "R_SkyStartFrame",
            "R_SetSkyBox",
            "R_Sky",
            "R_ResetSkyBox",
            "R_Sky_Init",
        ],
    ),
    (
        "r_stats.c",
        &[
            "r_speeds_graph",
            "r_speeds_graph_filter",
            "r_speeds_graph_length",
            "r_speeds_graph_seconds",
            "r_speeds_graph_x",
            "r_speeds_graph_y",
            "r_speeds_graph_width",
            "r_speeds_graph_height",
            "r_speeds_graph_maxtimedelta",
            "r_speeds_graph_maxdefault",
            "r_stat_name",
            "r_timereport_active",
            "R_TimeReport",
            "R_TimeReport_BeginFrame",
            "R_TimeReport_EndFrame",
        ],
    ),
    ("snd_mem.c", &["Snd_CreateRingBuffer", "S_LoadSound"]),
    ("snd_mix.c", &["S_SetUnderwaterIntensity", "S_MixToBuffer"]),
    (
        "snd_ogg.c",
        &["OGG_OpenLibrary", "OGG_CloseLibrary", "OGG_LoadVorbisFile"],
    ),
    (
        "snd_sdl.c",
        &[
            "SndSys_Init",
            "SndSys_Shutdown",
            "SndSys_Submit",
            "SndSys_GetSoundTime",
            "SndSys_LockRenderBuffer",
            "SndSys_UnlockRenderBuffer",
            "SndSys_SendKeyEvents",
        ],
    ),
    ("snd_wav.c", &["S_LoadWavFile", "wav_fetcher"]),
    (
        "snd_xmp.c",
        &["XMP_OpenLibrary", "XMP_CloseLibrary", "XMP_LoadModFile"],
    ),
    (
        "sv_demo.c",
        &[
            "SV_StartDemoRecording",
            "SV_WriteDemoMessage",
            "SV_StopDemoRecording",
            "SV_WriteNetnameIntoDemo",
        ],
    ),
    (
        "sv_ents.c",
        &[
            "EntityState_DeltaBits",
            "EntityState_WriteExtendBits",
            "EntityState_WriteFields",
            "EntityState_WriteUpdate",
            "EntityFrame_AddFrame_Server",
            "EntityFrame_WriteFrame",
            "SV_WriteEntitiesToClient",
        ],
    ),
    ("sv_ents4.c", &["EntityFrame4_WriteFrame"]),
    (
        "sv_ents5.c",
        &[
            "EntityFrame5_FreeDatabase",
            "EntityState5_WriteUpdate",
            "EntityFrame5_WriteFrame",
            "EntityFrame5_AllocDatabase",
            "EntityFrame5_LostFrame",
            "EntityFrame5_AckFrame",
        ],
    ),
    (
        "sv_ents_csqc.c",
        &["EntityFrameCSQC_LostFrame", "EntityFrameCSQC_WriteFrame"],
    ),
    ("sv_ents_nq.c", &["EntityFrameQuake_WriteFrame"]),
    (
        "sv_move.c",
        &["SV_CheckBottom", "SV_movestep", "VM_SV_MoveToGoal"],
    ),
    (
        "sv_save.c",
        &["SV_Savegame_to", "SV_Savegame_f", "SV_Loadgame_f"],
    ),
    ("svbsp.c", &["SVBSP_Init", "SVBSP_AddPolygon"]),
    (
        "taskqueue.c",
        &[
            "taskqueue_minthreads",
            "taskqueue_maxthreads",
            "taskqueue_tasksperthread",
            "TaskQueue_Init",
            "TaskQueue_Shutdown",
            "TaskQueue_Frame",
            "TaskQueue_Enqueue",
            "TaskQueue_Yield",
            "TaskQueue_IsDone",
            "TaskQueue_WaitForTaskDone",
            "TaskQueue_Setup",
            "TaskQueue_Task_CheckTasksDone",
        ],
    ),
    (
        "thread_sdl.c",
        &[
            "Thread_Init",
            "Thread_Shutdown",
            "Thread_HasThreads",
            "_Thread_CreateMutex",
            "_Thread_DestroyMutex",
            "_Thread_LockMutex",
            "_Thread_UnlockMutex",
            "_Thread_CreateCond",
            "_Thread_DestroyCond",
            "_Thread_CondSignal",
            "_Thread_CondBroadcast",
            "_Thread_CondWait",
            "_Thread_CreateThread",
            "_Thread_WaitThread",
            "_Thread_CreateBarrier",
            "_Thread_DestroyBarrier",
            "_Thread_WaitBarrier",
            "_Thread_AtomicGet",
            "_Thread_AtomicSet",
            "_Thread_AtomicAdd",
            "_Thread_AtomicIncRef",
            "_Thread_AtomicDecRef",
            "_Thread_AtomicTryLock",
            "_Thread_AtomicLock",
            "_Thread_AtomicUnlock",
        ],
    ),
    (
        "utf8lib.c",
        &[
            "utf8_enable",
            "u8_quake2utf8map",
            "u8_Init",
            "u8_strlen",
            "u8_strnlen",
            "u8_bytelen",
            "u8_byteofs",
            "u8_charidx",
            "u8_prevbyte",
            "u8_getchar_utf8_enabled",
            "u8_getnchar_utf8_enabled",
            "u8_fromchar",
            "u8_encodech",
            "u8_COM_StringLengthNoColors",
            "u8_strpad",
            "u8_strpad_colorcodes",
            "u8_toupper",
            "u8_tolower",
            "towtf8",
            "fromwtf8",
            "wstrlen",
        ],
    ),
    (
        "wad.c",
        &[
            "W_UnloadAll",
            "W_GetLumpName",
            "W_LoadTextureWadFile",
            "W_ConvertWAD3TextureBGRA",
            "W_GetTextureBGRA",
        ],
    ),
    (
        "world.c",
        &[
            "World_Init",
            "World_Shutdown",
            "World_Start",
            "World_End",
            "World_ClearLink",
            "World_RemoveLink",
            "World_InsertLinkBefore",
            "World_PrintAreaStats",
            "World_SetSize",
            "World_UnlinkAll",
            "World_UnlinkEdict",
            "World_EntitiesInBox",
            "World_LinkEdict",
        ],
    ),
    (
        "zone.c",
        &[
            "Mem_ExpandableArray_AllocRecord",
            "Mem_ExpandableArray_FreeArray",
            "Mem_ExpandableArray_FreeRecord",
            "Mem_ExpandableArray_IndexRange",
            "Mem_ExpandableArray_NewArray",
            "Mem_ExpandableArray_RecordAtIndex",
            "Mem_IsAllocated",
            "Mem_PrintList",
            "Mem_PrintStats",
            "Mem_TotalAllocated",
            "Memory_Init",
            "Memory_Init_Commands",
            "Memory_Shutdown",
            "_Mem_Alloc",
            "_Mem_AllocPool",
            "_Mem_CheckSentinels",
            "_Mem_CheckSentinelsGlobal",
            "_Mem_EmptyPool",
            "_Mem_Free",
            "_Mem_FreePool",
            "_Mem_strdup",
            "developer_memory",
            "developer_memorydebug",
            "developer_memoryreportlargerthanmb",
            "mem_bigendian",
            "mem_mutex",
            "sentinel_seed",
            "sys_memsize_physical",
            "sys_memsize_virtual",
            "tempmempool",
            "zonemempool",
        ],
    ),
];

/// The parts of C files that are migrated, with the symbols they export. Each is between an
/// `#ifndef` with its name and the `#endif` or `#else` for it.
const MIGRATED_PARTS: &[(&str, &str, &[&str])] = &[
    (
        "fs.c",
        "fs_files",
        &[
            "FS_Close",
            "FS_Deflate",
            "FS_FileFromData",
            "FS_FileSize",
            "FS_Getc",
            "FS_Inflate",
            "FS_LoadFile",
            "FS_OpenPackedFile",
            "FS_Print",
            "FS_Purge",
            "FS_Read",
            "FS_RemoveOnClose",
            "FS_Seek",
            "FS_SysLoadFile",
            "FS_SysOpen",
            "FS_Tell",
            "FS_UnGetc",
            "FS_Write",
            "FS_WriteFile",
            "FS_WriteFileInBlocks",
        ],
    ),
    (
        "gl_rmain.c",
        "gl_rmain_framedata",
        &[
            "R_BufferData_NewFrame",
            "R_BufferData_Reset",
            "R_BufferData_Store",
            "R_FrameData_Alloc",
            "R_FrameData_NewFrame",
            "R_FrameData_Reset",
            "R_FrameData_ReturnToMark",
            "R_FrameData_SetMark",
            "R_FrameData_Store",
        ],
    ),
    (
        "model_brush.c",
        "model_brush_bsp",
        &[
            "Mod_BSP_BoxTouchingLeafPVS",
            "Mod_BSP_BoxTouchingPVS",
            "Mod_BSP_BoxTouchingVisibleLeafs",
            "Mod_BSP_FatPVS",
            "Mod_BSP_FindBoxClusters",
            "Mod_BSP_FindNonSolidLocation",
            "Mod_BSP_GetPVS",
            "Mod_BSP_PointInLeaf",
            "Mod_Q1BSP_AmbientSoundLevelsForPoint",
            "Mod_Q3BSP_LightPoint",
            "Mod_Q3BSP_TraceLineOfSight",
        ],
    ),
    (
        "model_brush.c",
        "model_brush_hulls",
        &[
            "Collision_ClipTrace_Box",
            "Collision_ClipTrace_Point",
            "Mod_BSP_LightPoint",
            "Mod_Q1BSP_NativeContentsFromSuperContents",
            "Mod_Q1BSP_PointSuperContents",
            "Mod_Q1BSP_RoundUpToHullSize",
            "Mod_Q1BSP_SuperContentsFromNativeContents",
            "Mod_Q1BSP_TraceBox",
            "Mod_Q1BSP_TraceLine",
            "Mod_Q1BSP_TraceLineAgainstSurfaces",
            "Mod_Q1BSP_TraceLineOfSight",
            "Mod_Q1BSP_TracePoint",
        ],
    ),
    (
        "model_brush.c",
        "model_brush_portals",
        &[
            "Mod_BSP_LoadNodes_RecursiveSetParent",
            "Mod_BSP_MakePortals",
        ],
    ),
    (
        "model_brush.c",
        "model_brush_quake3",
        &[
            "Mod_Q3BSP_Load",
            "Mod_Q3BSP_NativeContentsFromSuperContents",
            "Mod_Q3BSP_SuperContentsFromNativeContents",
        ],
    ),
    (
        "model_brush.c",
        "model_brush_trace",
        &[
            "Mod_CollisionBIH_PointSuperContents",
            "Mod_CollisionBIH_PointSuperContents_Mesh",
            "Mod_CollisionBIH_TraceBox",
            "Mod_CollisionBIH_TraceBrush",
            "Mod_CollisionBIH_TraceLine",
            "Mod_CollisionBIH_TraceLineAgainstSurfaces",
            "Mod_CollisionBIH_TraceLineOfSight",
            "Mod_CollisionBIH_TracePoint",
            "Mod_CollisionBIH_TracePoint_Mesh",
        ],
    ),
    (
        "model_brush.c",
        "model_brush_tree",
        &["Mod_MakeCollisionBIH"],
    ),
    (
        "model_shared.c",
        "model_shared_geometry",
        &[
            "Mod_AllocSurfMesh",
            "Mod_BuildNormals",
            "Mod_BuildTextureVectorsFromNormals",
            "Mod_BuildVBOs",
            "Mod_CreateCollisionMesh",
            "Mod_MakeSortedSurfaces",
            "Mod_RemoveDegenerateTriangles",
            "Mod_SetDrawSkyAndWater",
            "Mod_ShadowMesh_AddMesh",
            "Mod_ShadowMesh_Begin",
            "Mod_ShadowMesh_Finish",
            "Mod_ShadowMesh_Free",
            "Mod_SnapVertices",
            "Mod_ValidateElements",
        ],
    ),
    (
        "model_shared.c",
        "model_shared_materials",
        &[
            "Mod_CountSkinFiles",
            "Mod_CreateShaderPass",
            "Mod_FreeQ3Shaders",
            "Mod_FreeSkinFiles",
            "Mod_LoadCustomMaterial",
            "Mod_LoadQ3Shaders",
            "Mod_LoadSkinFiles",
            "Mod_LoadTextureFromQ3Shader",
            "Mod_UnloadCustomMaterial",
        ],
    ),
    (
        "model_shared.c",
        "model_shared_mesh",
        &[
            "Mod_Mesh_AddSurface",
            "Mod_Mesh_AddTriangle",
            "Mod_Mesh_Finalize",
            "Mod_Mesh_GetTexture",
            "Mod_Mesh_IndexForVertex",
            "Mod_Mesh_Reset",
            "Mod_Mesh_Validate",
        ],
    ),
    (
        "prvm_cmds.c",
        "prvm_cmds_buffers",
        &[
            "BufStr_Del",
            "BufStr_FindCreateReplace",
            "BufStr_Flush",
            "BufStr_Set",
            "VM_buf_copy",
            "VM_buf_create",
            "VM_buf_cvarlist",
            "VM_buf_del",
            "VM_buf_getsize",
            "VM_buf_implode",
            "VM_buf_loadfile",
            "VM_buf_sort",
            "VM_buf_writefile",
            "VM_bufstr_add",
            "VM_bufstr_find",
            "VM_bufstr_free",
            "VM_bufstr_get",
            "VM_bufstr_set",
            "VM_matchpattern",
        ],
    ),
];

/// The file whose functions and variables only get other names in itself. The C code of the other
/// files uses the Rust version, so that both versions of them give programs their texts in the same
/// way, and have the same programs and settings. Of some functions, `engine.c` has its own versions
/// for the tests of other files; in the oracle, the Rust versions of these aren't exported.
const USED_BY_ALL: [&str; 3] = ["image.c", "prvm_edict.c", "zone.c"];
/// The same for a part of a file. The other files, also those in Rust, use the files that `engine.c`
/// makes up.
const FILES_PART: &str = "fs_files";
/// What it needs from the rest of `fs.c`.
const FILE_TYPES: [(&str, &str); 3] = [
    ("#if USE_RWOPS\n", "#define FILEDESC_WRITE WriteAll\n"),
    ("// Magic numbers of a ZIP file", "} z_stream;\n#endif\n"),
    ("// ------ PK3 files on disk", "} pack_t;\n"),
];
/// `sv_save.c` compares the program with those in the list that all files use.
const SAVE: &str = "#undef SV_Savegame_to\n#define SV_Savegame_to oracle_save_program\n";

/// Parts of files that the C code needs, when the rest of the file would need half
/// of the engine: from the first text up to the next occurrence of the second.
const PARTS: &[(&str, &str, &str)] = &[
    ("cmd.c", "qbool Cmd_QuoteString(", "\n}\n"),
    ("common.c", "void SZ_Clear (sizebuf_t *buf)\n", "\n}\n"),
    ("common.c", "unsigned char *SZ_GetSpace (", "\n}\n"),
    ("common.c", "void SZ_Write (", "\n}\n"),
    ("common.c", "size_t\nCOM_StringLengthNoColors(", "\n}\n"),
    ("common.c", "char *dp_stpecpy(", "\n}\n"),
    ("common.c", "float Com_CalcRoll (", "\n}\n"),
    (
        "model_alias.c",
        "cvar_t r_skeletal_debugbone =",
        "\"r_skeletal_debugtranslatez\", \"1\", \"development cvar for testing skeletal model code\"};\n",
    ),
    (
        "model_alias.c",
        "void Mod_Skeletal_BuildTransforms(",
        "\n}\n",
    ),
    ("model_brush.c", "void Collision_ClipTrace_Box(", "\n}\n"),
    ("model_brush.c", "void Collision_ClipTrace_Point(", "\n}\n"),
    ("model_brush.c", "bih_t *Mod_MakeCollisionBIH(", "\n}\n"),
    (
        "model_shared.c",
        "texture_shaderpass_t *Mod_CreateShaderPass(",
        "\n}\n",
    ),
    (
        "model_shared.c",
        "void Mod_BuildTextureVectorsFromNormals(",
        "\n}\n",
    ),
    ("gl_rmain.c", "void R_CalcSprite_Vertex3f(", "\n}\n"),
    ("zone.c", "void Mem_ExpandableArray_NewArray(", "\n}\n"),
    ("zone.c", "void Mem_ExpandableArray_FreeArray(", "\n}\n"),
    ("zone.c", "void *Mem_ExpandableArray_AllocRecord(", "\n}\n"),
    ("zone.c", "size_t Mem_ExpandableArray_IndexRange(", "\n}\n"),
    (
        "zone.c",
        "void *Mem_ExpandableArray_RecordAtIndex(",
        "\n}\n",
    ),
    ("sys_shared.c", "int Sys_CheckParm (", "\n}\n"),
    ("common.c", "size_t dp__strlcpy(", "\n}\n"),
    ("common.c", "void FindFraction(", "\n}\n"),
    ("common.c", "size_t COM_ToLowerString(", "\n}\n"),
    ("fs.c", "const char *FS_FileWithoutPath (", "\n}\n"),
    ("fs.c", "const char *FS_FileExtension (", "\n}\n"),
    ("fs.c", "void FS_SanitizePath(", "\n}\n"),
    ("fs.c", "void FS_StripExtension (", "\n}\n"),
    ("fs.c", "void FS_DefaultExtension (", "\n}\n"),
    ("common.c", "qbool COM_ParseToken_Simple(", "\n}\n"),
    ("common.c", "qbool COM_ParseToken_QuakeC(", "\n}\n"),
    ("common.c", "qbool COM_ParseToken_Console(", "\n}\n"),
    ("zone.c", "void Mem_ExpandableArray_FreeRecord(", "\n}\n"),
    ("prvm_cmds.c", "static void BufStr_Expand(", "\n}\n"),
    ("prvm_cmds.c", "static void BufStr_Shrink(", "\n}\n"),
    (
        "prvm_cmds.c",
        "prvm_stringbuffer_t *BufStr_FindCreateReplace (",
        "\n}\n",
    ),
    ("prvm_cmds.c", "void BufStr_Set(", "\n}\n"),
    ("prvm_cmds.c", "void BufStr_Del(", "\n}\n"),
    ("prvm_cmds.c", "void BufStr_Flush(", "\n}\n"),
    (
        "snd_ogg.c",
        "typedef struct\n{\n\tsize_t\t(*read_func)",
        "} OggVorbis_File;\n",
    ),
    (
        "snd_ogg.c",
        "typedef struct\n{\n\tunsigned char *buffer;",
        "} ov_decode_t;\n",
    ),
    (
        "snd_ogg.c",
        "// Per-sfx data structure\n",
        "} ogg_stream_perchannel_t;\n",
    ),
    ("snd_xmp.c", "struct xmp_channel {\n", "};\n"),
    ("snd_xmp.c", "struct xmp_module {\n", "};\n"),
    ("snd_xmp.c", "struct xmp_module_info {\n", "};\n"),
    (
        "snd_xmp.c",
        "// Per-sfx data structure\n",
        "} xmp_stream_perchannel_t;\n",
    ),
];

/// Because of bug 7 in `KNOWN_BUGS.md`, this file doesn't remember the entities that it has
/// sent. The Rust version does, so it is compared with one that copies them, too.
const CORRECTED: &str = "sv_ents.c";
const COPY_START: &str = "\tn = info->firstentity % MAX_ENTITY_DATABASE;\n";
const COPY_END: &str = "sizeof(entity_state_t) * (numentities - e));\n";
const COPY: &str = "\tfor (e = 0;e < numentities;e++)
\t\td->entitydata[(info->firstentity + e) % MAX_ENTITY_DATABASE] = *entitydata[e];
";

const MODULES: &str = "#undef XMP_LoadModFile
#define XMP_LoadModFile oracle_load_module
qbool oracle_load_module(const char *filename, struct sfx_s *sfx);
";

/// Functions of `cvar.c` that `engine.c` also has, for the tests of other files.
const SETTINGS: [&str; 5] = [
    "Cvar_RegisterVariable",
    "Cvar_SetQuick",
    "Cvar_SetValueQuick",
    "Cvar_Callback",
    "Cvar_UpdateAllAutoCvars",
];

/// Functions of parts of files that `engine.c` also has, for the replacements of other files. The
/// real replacements aren't exported here.
const STAND_INS: [&str; 2] = ["Mod_LoadCustomMaterial", "Mod_LoadTextureFromQ3Shader"];

/// Makes functions visible to the tests that only their file uses.
fn visible(code: &str, symbols: &[&str]) -> String {
    let mut code = code.to_owned();
    for symbol in symbols {
        let named = format!(" {symbol}(");
        let pointer = named.replacen(' ', " *", 1);
        let named = [named, pointer.replace('(', " ("), pointer];
        let lines = code
            .split_inclusive('\n')
            .map(|line| match line.strip_prefix("static ") {
                Some(rest) if named.iter().any(|name| line.contains(name)) => rest,
                _ => line,
            });
        code = lines.collect();
    }
    code
}

fn main() {
    if std::env::var_os("CARGO_FEATURE_MEMORY_ASAN").is_some() {
        // AddressSanitizer has to be a part of the program: as a library, it wants to be the first.
        for argument in ["--whole-archive", "-l:libasan.a", "--no-whole-archive"] {
            println!("cargo:rustc-link-arg=-Wl,{argument}");
        }
        println!("cargo:rustc-link-arg=-lstdc++");
    }
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut build = cc::Build::new();
    // The flags of the engine's release build (OPTIM_RELEASE in makefile.inc),
    // since they decide how floating point code behaves.
    build
        .include(&engine)
        // Another SDL.h, so that this doesn't need the real one.
        .include("src/sdl")
        // What a part of a file needs from the rest of it.
        .include("src")
        .no_default_flags(true)
        .flag("-O3")
        .flag("-fno-math-errno")
        .flag("-fno-trapping-math")
        .flag("-fPIC")
        .flag("-D_FILE_OFFSET_BITS=64")
        .flag("-D__KERNEL_STRICT_NAMES")
        // As in the client, which is the only one that these matter for.
        .flag("-DCONFIG_VIDEO_CAPTURE")
        .flag("-DCONFIG_MENU")
        .flag("-DUSEXMP")
        .warnings(false);
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64") {
        build.flag("-mno-avx");
    }

    // Both sides call these. The linker reads the library before it knows that
    // the Rust side needs them, so ask for one of them from the start.
    let services = "src/engine.c";
    println!("cargo::rerun-if-changed={services}");
    println!("cargo::rerun-if-changed=../bridge.c");
    println!("cargo::rerun-if-changed=../bridge_common.c");
    println!("cargo::rerun-if-changed=../bridge_sdl.c");
    println!("cargo::rerun-if-changed=src/sdl/SDL.h");
    println!("cargo::rerun-if-changed=src/sdl/SDL_thread.h");
    println!("cargo::rustc-link-arg=-Wl,-u,Con_Printf");
    build.file(services);
    for variant in ["src/forced_game.c", "src/no_modules.c"] {
        println!("cargo::rerun-if-changed={variant}");
        build.file(variant);
    }

    // `engine.c` includes these. In a file of their own, the linker wouldn't find
    // them either.
    let mut parts = String::new();
    for (file, start, end) in PARTS {
        let path = engine.join(file);
        println!("cargo::rerun-if-changed={}", path.display());
        let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
        let (_, rest) = text.split_once(start).expect("the start of a part");
        let (part, _) = rest.split_once(end).expect("the end of a part");
        parts += &[start, part, end].concat();
    }
    let out = std::env::var("OUT_DIR").unwrap();
    std::fs::write(Path::new(&out).join("parts.h"), parts).unwrap();
    build.include(&out);

    for (file, symbols) in FILES {
        let path = engine.join(file);
        println!("cargo::rerun-if-changed={}", path.display());
        if *file == CORRECTED {
            let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
            let (before, rest) = text.split_once(COPY_START).expect("where it copies");
            let (_, after) = rest.split_once(COPY_END).expect("where that ends");
            let path = Path::new(&out).join(file);
            std::fs::write(&path, [before, COPY, after].concat()).unwrap();
            build.file(path);
        } else if *file == "snd_mem.c" {
            // It loads modules that a test makes up, see `engine.c`.
            let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
            let include = "#include \"snd_xmp.h\"\n";
            let (before, after) = text.split_once(include).expect("where it is declared");
            let path = Path::new(&out).join(file);
            std::fs::write(&path, [before, include, MODULES, after].concat()).unwrap();
            build.file(path);
        } else if *file == "cvar.c" {
            // Other files use the functions of `engine.c` with these names.
            let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
            let include = "#include \"quakedef.h\"\n";
            let (before, after) = text.split_once(include).expect("where it includes");
            let names = SETTINGS.map(|name| format!("#define {name} c_{name}\n"));
            let path = Path::new(&out).join(file);
            std::fs::write(&path, [before, include, &names.concat(), after].concat()).unwrap();
            build.file(path);
        } else if *file == "prvm_exec.c" {
            // Tests also use vectors that partly overlap. Without this, GCC assumes that
            // there are none, and the result depends on the optimization.
            let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
            let option = "#pragma GCC optimize(\"no-strict-aliasing\")\n";
            let path = Path::new(&out).join(file);
            std::fs::write(&path, [option, &text].concat()).unwrap();
            build.file(path);
        } else if *file == "model_alias.c" {
            // `engine.c` has a few of its functions for other files, and parts of other files
            // that it uses really exist here.
            let mut names = String::new();
            let parts = MIGRATED_PARTS.iter();
            let parts = parts.filter(|(_, part, _)| part.starts_with("model_"));
            let used = parts.flat_map(|(_, _, symbols)| symbols.iter());
            let used = used.filter(|symbol| !STAND_INS.contains(symbol));
            for symbol in symbols.iter().chain(used) {
                names += &format!("#undef {symbol}\n#define {symbol} c_{symbol}\n");
            }
            let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
            let path = Path::new(&out).join(file);
            std::fs::write(&path, names + &text).unwrap();
            build.file(path);
            continue;
        } else if USED_BY_ALL.contains(file) {
            let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
            let names = symbols
                .iter()
                .map(|symbol| format!("#define {symbol} c_{symbol}\n"));
            let path = Path::new(&out).join(file);
            std::fs::write(
                &path,
                names.collect::<String>() + SAVE + &visible(&text, symbols),
            )
            .unwrap();
            build.file(path);
            continue;
        } else {
            build.file(path);
        }
        for symbol in *symbols {
            build.define(symbol, format!("c_{symbol}").as_str());
        }
    }
    for (file, part, symbols) in MIGRATED_PARTS {
        let path = engine.join(file);
        println!("cargo::rerun-if-changed={}", path.display());
        let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
        let mut code = String::new();
        // These are lists in the middle of something else.
        let is_list = |line: &str| line.contains("offsets") || line.contains("shader_glsl");
        let is_header = |line: &&str| line.starts_with("#include") && !is_list(line);
        if *part == FILES_PART {
            // Many of them are only for one operating system.
            let (headers, _) = text.split_once(FILE_TYPES[0].0).expect("the first type");
            code += headers;
        } else {
            for line in text.lines().filter(is_header) {
                code += &[line, "\n"].concat();
            }
        }
        // Tests of other files have their own versions of some of these functions. They, and
        // the C files that call them, get other names.
        for symbol in *symbols {
            if *part != FILES_PART && !STAND_INS.contains(symbol) {
                build.define(symbol, format!("oracle_{symbol}").as_str());
            }
            code += &format!("#undef {symbol}\n#define {symbol} c_{symbol}\n");
        }
        if *part == FILES_PART {
            for (start, end) in FILE_TYPES {
                let (_, rest) = text.split_once(start).expect("the start of a type");
                let (types, _) = rest.split_once(end).expect("the end of a type");
                code += &[start, types, end].concat();
            }
        }
        code += &format!("#include \"{part}.h\"\n");
        println!("cargo::rerun-if-changed=src/{part}.h");
        let name = format!("DP_RUST_{}", part.to_uppercase());
        for rest in text.split(&format!("#ifndef {name}\n")).skip(1) {
            let (part, _) = rest
                .split_once(&format!("#endif // {name}\n"))
                .expect("the end of a part");
            let part = part
                .split_once(&format!("#else // {name}\n"))
                .map_or(part, |(part, _)| part);
            code += part;
        }
        let code = visible(&code, symbols);
        let path = Path::new(&out).join(format!("{part}.c"));
        std::fs::write(&path, code).unwrap();
        build.file(path);
    }
    build.compile("dp_original_c");
}
