import { cancelUpload, createUpload, finalizeUpload, getUpload, sendChunk, type UploadScope } from "../../api/files";

const CHUNK_SIZE = 4 * 1024 * 1024;
const MAX_ATTEMPTS = 4;

interface UploadOptions {
  scope: UploadScope;
  path: string;
  file: File;
  onProgress: (fraction: number) => void;
  signal: AbortSignal;
}

export async function uploadFile({ scope, path, file, onProgress, signal }: UploadOptions): Promise<string> {
  const session = await createUpload(scope, path, file.size);
  const uploadId = session.upload_id;
  try {
    let offset = session.offset;
    let attempts = 0;
    while (offset < file.size) {
      const start = offset;
      const end = Math.min(start + CHUNK_SIZE, file.size);
      try {
        const status = await sendChunk(
          scope,
          uploadId,
          start,
          file.slice(start, end),
          (loaded) => onProgress((start + loaded) / file.size),
          signal,
        );
        offset = status.offset;
        attempts = 0;
      } catch (error) {
        if (signal.aborted || ++attempts >= MAX_ATTEMPTS) throw error;
        offset = (await getUpload(scope, uploadId)).offset;
      }
    }
    await finalizeUpload(scope, uploadId);
    return uploadId;
  } catch (error) {
    await cancelUpload(scope, uploadId).catch(() => undefined);
    throw error;
  }
}
