const startOfDay = (date: Date) =>
  new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();

export type ProjectDay = {
  day: 'today' | 'yesterday' | 'earlier';
  /** "3:11 PM" */
  time: string;
  /** "Nov 14", or "Nov 14, 2025" for another year. */
  date: string;
};

export function describeProjectDay(value: string | null | undefined): ProjectDay | null {
  if (!value) {
    return null;
  }
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    return null;
  }
  const now = new Date();
  const days = Math.round((startOfDay(now) - startOfDay(date)) / 86_400_000);
  let day: ProjectDay['day'] = 'earlier';
  if (days === 0) {
    day = 'today';
  } else if (days === 1) {
    day = 'yesterday';
  }
  return {
    day,
    time: date.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' }),
    date: date.toLocaleDateString(undefined, {
      month: 'short',
      day: 'numeric',
      ...(date.getFullYear() === now.getFullYear() ? {} : { year: 'numeric' }),
    }),
  };
}

/** "Today, 3:11 PM", "Yesterday", "Nov 14", or "Nov 14, 2025" for another year. */
export function formatProjectTime(
  value: string | null | undefined,
  labels: { today: string; yesterday: string },
): string | null {
  const described = describeProjectDay(value);
  if (!described) {
    return null;
  }
  if (described.day === 'today') {
    return `${labels.today}, ${described.time}`;
  }
  if (described.day === 'yesterday') {
    return labels.yesterday;
  }
  return described.date;
}
