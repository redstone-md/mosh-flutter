// The Node host keeps devices, the request handle each joined and the
// retired request handles, with what each was rotated into, in one SQLite
// file.
import { DatabaseSync } from "node:sqlite";
import type { Device, DeviceHandle, DeviceStore, RequestHandle } from "./store.ts";

// `apns`, `voip` and `environment` are an iPhone's, `fcm` an Android phone's.
const SCHEMA = `CREATE TABLE IF NOT EXISTS devices (
  handle TEXT PRIMARY KEY,
  secret_hash TEXT NOT NULL,
  platform TEXT NOT NULL CHECK (platform IN ('apple', 'fcm')),
  apns TEXT,
  voip TEXT,
  environment TEXT,
  fcm TEXT
) STRICT`;

const COLUMNS = "handle, secret_hash, platform, apns, voip, environment, fcm";

/** A device row read back; `request` stays in the table. */
function deviceOf(row: Record<string, unknown>): Device {
  const text = (value: unknown) => (value === null ? null : String(value));
  // Only Device rows are written, so the handle column holds device handles.
  const owner = { handle: String(row.handle) as DeviceHandle, secretHash: String(row.secret_hash) };
  if (row.platform === "fcm") return { ...owner, platform: "fcm", fcm: text(row.fcm) };
  return {
    ...owner,
    platform: "apple",
    apns: text(row.apns),
    voip: text(row.voip),
    environment: row.environment === "sandbox" ? "sandbox" : "production",
  };
}

/** The device table in one SQLite file (`:memory:` for tests). */
export class SqliteStore implements DeviceStore {
  private readonly db: DatabaseSync;

  constructor(path: string) {
    this.db = new DatabaseSync(path);
    this.db.exec(SCHEMA);
    this.addPlatforms();
    this.addRequests();
  }

  async get(handle: DeviceHandle): Promise<Device | undefined> {
    const row = this.db.prepare(`SELECT ${COLUMNS} FROM devices WHERE handle = ?`).get(handle);
    return row && deviceOf(row);
  }

  async put(device: Device): Promise<void> {
    const apple = device.platform === "apple" ? device : undefined;
    this.db
      .prepare(`INSERT INTO devices (handle, secret_hash, platform, apns, voip, environment, fcm)
        VALUES (?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT (handle) DO UPDATE SET platform = excluded.platform, apns = excluded.apns,
          voip = excluded.voip, environment = excluded.environment, fcm = excluded.fcm`)
      .run(
        device.handle, device.secretHash, device.platform, apple?.apns ?? null, apple?.voip ?? null,
        apple?.environment ?? null, device.platform === "fcm" ? device.fcm : null,
      );
  }

  async delete(handle: DeviceHandle): Promise<void> {
    this.db.prepare("DELETE FROM devices WHERE handle = ?").run(handle);
  }

  async forgetToken(handle: DeviceHandle, token: string): Promise<void> {
    this.db
      .prepare(`UPDATE devices SET
        apns = CASE WHEN apns = ?1 THEN NULL ELSE apns END,
        voip = CASE WHEN voip = ?1 THEN NULL ELSE voip END,
        fcm = CASE WHEN fcm = ?1 THEN NULL ELSE fcm END
        WHERE handle = ?2`)
      .run(token, handle);
  }

  async joinRequest(handle: DeviceHandle, request: RequestHandle): Promise<boolean> {
    return this.transaction(() => {
      if (this.successor(request)) return false;
      this.db.prepare("UPDATE devices SET request = ? WHERE handle = ?").run(request, handle);
      return true;
    });
  }

  async requestMembers(request: RequestHandle, limit: number): Promise<Device[]> {
    return this.db
      .prepare(`SELECT ${COLUMNS} FROM devices WHERE request = ? ORDER BY handle LIMIT ?`)
      .all(request, limit)
      .map(deviceOf);
  }

  async rotateRequest(from: RequestHandle, to: RequestHandle): Promise<boolean> {
    return this.transaction(() => {
      if (this.successor(from)) return true;
      const targetInto = this.successor(to);
      if (targetInto && targetInto !== from) return false;
      this.db.prepare("INSERT INTO retired_requests (handle, successor) VALUES (?, ?)").run(from, to);
      this.db.prepare("DELETE FROM retired_requests WHERE handle = ?").run(to);
      this.db.prepare("UPDATE devices SET request = ? WHERE request = ?").run(to, from);
      return true;
    });
  }

  async retiredInto(request: RequestHandle): Promise<RequestHandle | undefined> {
    return this.successor(request);
  }

  private successor(request: RequestHandle): RequestHandle | undefined {
    const row = this.db.prepare("SELECT successor FROM retired_requests WHERE handle = ?").get(request);
    // Only rotateRequest writes the table, so the column holds request handles.
    return row && (String(row.successor) as RequestHandle);
  }

  /** Runs `body` as one write: BEGIN IMMEDIATE takes the lock before its reads. */
  private transaction<T>(body: () => T): T {
    this.db.exec("BEGIN IMMEDIATE");
    try {
      const result = body();
      this.db.exec("COMMIT");
      return result;
    } catch (error) {
      this.db.exec("ROLLBACK");
      throw error;
    }
  }

  /** A file from before request wakes has no request column or retired handles; both are added, keeping its devices. */
  private addRequests(): void {
    const columns = this.db.prepare("SELECT name FROM pragma_table_info('devices')").all();
    if (!columns.some((column) => column.name === "request")) {
      this.db.exec("ALTER TABLE devices ADD COLUMN request TEXT");
    }
    this.db.exec(`CREATE INDEX IF NOT EXISTS devices_by_request ON devices (request);
      CREATE TABLE IF NOT EXISTS retired_requests (handle TEXT PRIMARY KEY, successor TEXT NOT NULL) STRICT`);
  }

  /** A file from before FCM holds only iPhones and requires an environment; rebuilt once, keeping them. */
  private addPlatforms(): void {
    const columns = this.db.prepare("SELECT name FROM pragma_table_info('devices')").all();
    if (columns.some((column) => column.name === "platform")) return;
    this.db.exec(`BEGIN;
      ALTER TABLE devices RENAME TO devices_before_fcm;
      ${SCHEMA};
      INSERT INTO devices (handle, secret_hash, platform, apns, voip, environment)
        SELECT handle, secret_hash, 'apple', apns, voip, environment FROM devices_before_fcm;
      DROP TABLE devices_before_fcm;
      COMMIT;`);
  }
}
