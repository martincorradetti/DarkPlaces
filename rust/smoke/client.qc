// Client program for the engine smoke test (see smoke.py): keeps what the server's program
// sends for each thing in the last round. When the thing 200 comes, prints it and quits.

entity self;
float time;
void end_sys_globals;
.vector origin;
void end_sys_fields;

void(entity e) remove = #15;
void(string command, ...) localcmd = #46;
void(string s, ...) print = #339;
float() ReadByte = #360;
float() ReadCoord = #364;
string(string format, ...) sprintf = #627;

.entity next;
.float number, place, sum;
entity things;
float removed;

entity(float n) find_thing =
{
	local entity thing;
	for (thing = things; thing; thing = thing.next)
		if (thing.number == n)
			return thing;
	return things;
};

void() report =
{
	local float n;
	local entity thing;
	for (n = 1; n <= 50; n = n + 1)
	{
		thing = find_thing(n);
		if (thing.number == n)
			print("SMOKE shared ", sprintf("%d %.9g %d\n", n, thing.place, thing.sum));
	}
	print("SMOKE shared, removed ", sprintf("%d\n", removed));
};

void(float is_new) CSQC_Ent_Update =
{
	local float i;
	self.number = ReadByte();
	ReadByte(); // how often and with which changes it comes depends on what got lost
	self.place = ReadCoord();
	self.sum = 0;
	for (i = 0; i < 100; i = i + 1)
		self.sum = self.sum + ReadByte();
	if (is_new)
	{
		self.next = things;
		things = self;
	}
	if (self.number == 200)
	{
		report();
		localcmd("quit\n");
	}
};

void() CSQC_Ent_Remove =
{
	local entity thing;
	removed = removed + 1;
	if (things == self)
		things = self.next;
	for (thing = things; thing; thing = thing.next)
		if (thing.next == self)
			thing.next = self.next;
	remove(self);
};

void(float version, string name, float number_of_version) CSQC_Init = {};
void(float width, float height, float menu_shown) CSQC_DrawHud = {};
void() CSQC_Shutdown = {};
float(float kind, float x, float y) CSQC_InputEvent = { return 0; };
float(string command) CSQC_ConsoleCommand = { return 0; };
