export function CopyNotes({ notes }: { notes: string[] }) {
  return (
    <div className="space-y-2">
      <p className="text-sm text-ink-2">
        The server is ready. These web maps keep the port they were copied with, so change it in their config before
        starting both servers at once:
      </p>
      <ul className="space-y-1">
        {notes.map((note) => (
          <li key={note} className="font-mono text-xs text-amber">
            {note}
          </li>
        ))}
      </ul>
    </div>
  );
}
