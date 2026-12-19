import type { PropertySection } from "./propertyDefs";

/** Bedrock Dedicated Server's own `server.properties` keys, which differ from Java Edition's. */
export const BEDROCK_PROPERTY_SECTIONS: readonly PropertySection[] = [
  {
    id: "general",
    label: "General",
    properties: [
      { key: "server-name", label: "Server name", hint: "Shown in the server list of Bedrock players.", kind: "text" },
      { key: "max-players", label: "Max players", hint: "Maximum number of players that can join at once.", kind: "number" },
      { key: "server-port", label: "Server port", hint: "UDP, managed by the instance port in Settings.", kind: "number", readOnly: true },
      { key: "server-portv6", label: "IPv6 port", hint: "UDP, picked by the panel so servers on one host never clash.", kind: "number", readOnly: true },
      { key: "enable-lan-visibility", label: "Show on the local network", hint: "Lists the server under Friends on the LAN. Turned off away from port 19132.", kind: "bool" },
      { key: "view-distance", label: "View distance", hint: "Chunks sent to each player, from 5 up.", kind: "number" },
      { key: "tick-distance", label: "Simulation distance", hint: "Chunks around each player that tick, from 4 to 12.", kind: "number" },
      { key: "player-idle-timeout", label: "Idle timeout", hint: "Minutes before an idle player is kicked. 0 never kicks.", kind: "number" },
    ],
  },
  {
    id: "gameplay",
    label: "Gameplay",
    properties: [
      { key: "gamemode", label: "Default game mode", hint: "Mode given to players when they first join.", kind: "select", options: ["survival", "creative", "adventure"] },
      { key: "force-gamemode", label: "Force game mode", hint: "Puts every player in the default game mode when they join.", kind: "bool" },
      { key: "difficulty", label: "Difficulty", hint: "Changes mob strength and hunger.", kind: "select", options: ["peaceful", "easy", "normal", "hard"] },
      { key: "allow-cheats", label: "Allow cheats", hint: "Lets operators use commands such as /give and /gamemode.", kind: "bool" },
      {
        key: "default-player-permission-level",
        label: "New player permissions",
        hint: "Visitors can only look around, members can play, operators can use commands.",
        kind: "select",
        options: ["visitor", "member", "operator"],
      },
      { key: "texturepack-required", label: "Require the world's packs", hint: "Players must accept the world's resource packs to join.", kind: "bool" },
    ],
  },
  {
    id: "world",
    label: "World",
    properties: [
      { key: "level-name", label: "World folder", hint: "Folder under worlds/ the world is saved in.", kind: "text" },
      { key: "level-seed", label: "Seed", hint: "Used when the world is first generated.", kind: "text" },
    ],
  },
  {
    id: "access",
    label: "Access & security",
    properties: [
      { key: "online-mode", label: "Require Xbox sign-in", hint: "Players must sign in with a Microsoft account to join.", kind: "bool" },
      { key: "allow-list", label: "Allow list", hint: "Only players on the allow list can join. Manage it on the Players tab.", kind: "bool" },
      { key: "content-log-file-enabled", label: "Content log file", hint: "Writes add-on errors to a log file in the server folder.", kind: "bool" },
    ],
  },
];
