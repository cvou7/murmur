// What the Stats screen shows, kept while the app runs so coming back from an
// artist's page finds it as it was. View state only.

import { newPeriod, type Period } from "./stats";

class StatsView {
  period = $state<Period>(newPeriod("month"));
  /** The year whose Wrapped is open; null is the Stats page itself. */
  wrapped = $state<number | null>(null);
  summary = $state(false);
  /** The plain page of charts and lists, or else the moving view. */
  details = $state(true);
}

export const statsView = new StatsView();

export function resetStatsView() {
  statsView.period = newPeriod("month");
  statsView.wrapped = null;
  statsView.summary = false;
  statsView.details = true;
}
