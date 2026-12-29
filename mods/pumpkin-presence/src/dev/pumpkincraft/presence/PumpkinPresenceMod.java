package dev.pumpkincraft.presence;

import java.io.File;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import net.fabricmc.api.ClientModInitializer;

/**
 * Lightweight, zero-Fabric-API-dependency client mod for unobfuscated Minecraft 26.x.
 * Polls live dimension, connected server IP, and singleplayer world name via reflection
 * and writes {@code .pumpkin-presence.json} in the instance game directory whenever state changes,
 * so PLauncher updates Discord Rich Presence dynamically.
 */
public final class PumpkinPresenceMod implements ClientModInitializer {

    private static volatile boolean started = false;

    @Override
    public void onInitializeClient() {
        if (started) {
            return;
        }
        started = true;
        Thread worker = new Thread(PumpkinPresenceMod::pollLoop, "pumpkin-presence-bridge");
        worker.setDaemon(true);
        worker.start();
    }

    private static void pollLoop() {
        String lastPayload = null;
        while (true) {
            try {
                Thread.sleep(1500L);
                Class<?> mcClass = Class.forName("net.minecraft.client.Minecraft");
                Method getInstance = mcClass.getMethod("getInstance");
                Object mc = getInstance.invoke(null);
                if (mc == null) {
                    continue;
                }

                Path gameDir = resolveGameDir(mcClass, mc);
                if (gameDir == null) {
                    continue;
                }

                Object level = getFieldValue(mcClass, mc, "level");
                String screen = level == null ? "menu" : "playing";
                String serverIp = null;
                String worldName = null;
                String dimension = null;

                if (level != null) {
                    Object serverData = invokeNoArg(mcClass, mc, "getCurrentServer");
                    if (serverData != null) {
                        Object ipObj = getFieldValue(serverData.getClass(), serverData, "ip");
                        if (ipObj instanceof String s && !s.isBlank()) {
                            serverIp = s.trim();
                        }
                    }

                    if (serverIp == null) {
                        Object spServer = invokeNoArg(mcClass, mc, "getSingleplayerServer");
                        if (spServer != null) {
                            worldName = extractWorldName(spServer);
                        }
                    }

                    Object dimKey = invokeNoArg(level.getClass(), level, "dimension");
                    if (dimKey != null) {
                        Object idObj = invokeNoArg(dimKey.getClass(), dimKey, "identifier");
                        if (idObj == null) {
                            idObj = invokeNoArg(dimKey.getClass(), dimKey, "location");
                        }
                        if (idObj != null) {
                            dimension = idObj.toString();
                        }
                    }
                }

                String json = buildJson(screen, serverIp, worldName, dimension);
                if (!json.equals(lastPayload)) {
                    writeAtomic(gameDir.resolve(".pumpkin-presence.json"), json);
                    lastPayload = json;
                }
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                return;
            } catch (Throwable ignored) {
                // Keep polling silently without ever disrupting gameplay
            }
        }
    }

    private static Path resolveGameDir(Class<?> mcClass, Object mc) {
        Object dir = getFieldValue(mcClass, mc, "gameDirectory");
        if (dir instanceof File f) {
            return f.toPath();
        }
        if (dir instanceof Path p) {
            return p;
        }
        String cwd = System.getProperty("user.dir");
        return cwd != null && !cwd.isBlank() ? Path.of(cwd) : null;
    }

    private static String extractWorldName(Object spServer) {
        Object worldData = invokeNoArg(spServer.getClass(), spServer, "getWorldData");
        if (worldData != null) {
            Object name = invokeNoArg(worldData.getClass(), worldData, "getLevelName");
            if (name instanceof String s && !s.isBlank()) {
                return s.trim();
            }
        }
        return "Singleplayer";
    }

    private static Object getFieldValue(Class<?> cls, Object target, String name) {
        Class<?> cur = cls;
        while (cur != null) {
            try {
                Field f = cur.getDeclaredField(name);
                f.setAccessible(true);
                return f.get(target);
            } catch (NoSuchFieldException e) {
                cur = cur.getSuperclass();
            } catch (Throwable t) {
                return null;
            }
        }
        return null;
    }

    private static Object invokeNoArg(Class<?> cls, Object target, String name) {
        try {
            Method m = cls.getMethod(name);
            return m.invoke(target);
        } catch (Throwable t) {
            return null;
        }
    }

    private static void writeAtomic(Path target, String content) {
        try {
            Path parent = target.getParent();
            if (parent != null) {
                Files.createDirectories(parent);
            }
            Path tmp = target.resolveSibling(target.getFileName().toString() + ".tmp");
            Files.writeString(tmp, content, StandardCharsets.UTF_8);
            Files.move(tmp, target, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
        } catch (Throwable ignored) {
            try {
                Files.writeString(target, content, StandardCharsets.UTF_8);
            } catch (Throwable ignored2) {
                // ignore
            }
        }
    }

    private static String buildJson(String screen, String server, String world, String dimension) {
        StringBuilder sb = new StringBuilder(160);
        sb.append('{');
        sb.append("\"screen\":").append(jsonStr(screen));
        sb.append(",\"server\":").append(jsonStr(server));
        sb.append(",\"world\":").append(jsonStr(world));
        sb.append(",\"dimension\":").append(jsonStr(dimension));
        sb.append('}');
        return sb.toString();
    }

    private static String jsonStr(String s) {
        if (s == null) {
            return "null";
        }
        StringBuilder sb = new StringBuilder(s.length() + 4);
        sb.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '"' -> sb.append("\\\"");
                case '\\' -> sb.append("\\\\");
                case '\n' -> sb.append("\\n");
                case '\r' -> sb.append("\\r");
                case '\t' -> sb.append("\\t");
                default -> {
                    if (c < 0x20) {
                        sb.append(String.format("\\u%04x", (int) c));
                    } else {
                        sb.append(c);
                    }
                }
            }
        }
        sb.append('"');
        return sb.toString();
    }
}
