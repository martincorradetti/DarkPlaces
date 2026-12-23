// com_game.c once more, as in a build with FORCEGAME, whose value a test can change here.

extern const char *oracle_forced_game;
#define FORCEGAME oracle_forced_game

#undef gamemode
#define gamemode forced_gamemode
#undef gamename
#define gamename forced_gamename
#undef gamenetworkfiltername
#define gamenetworkfiltername forced_gamenetworkfiltername
#undef gamedirname1
#define gamedirname1 forced_gamedirname1
#undef gamedirname2
#define gamedirname2 forced_gamedirname2
#undef gamescreenshotname
#define gamescreenshotname forced_gamescreenshotname
#undef gameuserdirname
#define gameuserdirname forced_gameuserdirname
#undef com_modname
#define com_modname forced_com_modname
#undef com_startupgamemode
#define com_startupgamemode forced_com_startupgamemode
#undef com_startupgamegroup
#define com_startupgamegroup forced_com_startupgamegroup
#undef COM_InitGameType
#define COM_InitGameType forced_COM_InitGameType
#undef COM_ChangeGameTypeForGameDirs
#define COM_ChangeGameTypeForGameDirs forced_COM_ChangeGameTypeForGameDirs

#include "../../../com_game.c"
