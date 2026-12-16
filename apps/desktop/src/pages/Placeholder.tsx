interface PlaceholderProps {
  title: string;
  description: string;
}

/** A stand-in page used until the real UI for a window is built. */
export function Placeholder({ title, description }: PlaceholderProps) {
  return (
    <main className="flex min-h-screen flex-col items-center justify-center gap-2 bg-neutral-50 p-6 text-neutral-900 dark:bg-neutral-900 dark:text-neutral-100">
      <h1 className="text-xl font-semibold">{title}</h1>
      <p className="text-sm text-neutral-500">{description}</p>
    </main>
  );
}
