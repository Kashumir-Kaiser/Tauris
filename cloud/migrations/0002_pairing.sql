-- The Windows launcher replaces this one-time verifier on each setup.
CREATE TABLE pairing (
  singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
  verifier TEXT NOT NULL,
  expires INTEGER NOT NULL
);
