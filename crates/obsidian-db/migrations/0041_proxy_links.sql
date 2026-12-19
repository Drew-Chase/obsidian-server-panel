CREATE TABLE proxy_links (
    proxy_id             INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    server_id            INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    name                 TEXT    NOT NULL, -- the server's name in the proxy's config
    position             INTEGER NOT NULL DEFAULT 0,
    fallback             INTEGER NOT NULL DEFAULT 1, -- tried in order when a player joins or is kicked
    previous_online_mode TEXT    DEFAULT NULL, -- restored when the link is removed
    previous_server_ip   TEXT    DEFAULT NULL,
    PRIMARY KEY (proxy_id, server_id)
);
CREATE UNIQUE INDEX idx_proxy_links_server ON proxy_links (server_id);
CREATE UNIQUE INDEX idx_proxy_links_name ON proxy_links (proxy_id, name);
