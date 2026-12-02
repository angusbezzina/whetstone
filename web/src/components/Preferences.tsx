import { useEffect, useState } from "react";
import { Monitor, Moon, Sun } from "lucide-react";
import { Switch } from "@/components/ui/switch";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { useDash, useRoute } from "@/state";

const THEME = "wh-theme";
type Theme = "system" | "light" | "dark";

/** Apply the chosen theme. Sharing inverts it, so leaving the rulebook is
 * unmistakable; the stored choice stays the person's own. */
function applyTheme(theme: Theme, invert: boolean) {
  const dark = theme === "dark" || (theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  if (invert) document.documentElement.setAttribute("data-theme", dark ? "light" : "dark");
  else if (theme === "system") document.documentElement.removeAttribute("data-theme");
  else document.documentElement.setAttribute("data-theme", theme);
  try {
    localStorage.setItem(THEME, theme);
  } catch {
    /* the choice holds for this tab */
  }
}

function useTheme(invert: boolean): [Theme, (theme: Theme) => void] {
  const [theme, setTheme] = useState<Theme>(() => {
    try {
      return (localStorage.getItem(THEME) as Theme) || "system";
    } catch {
      return "system";
    }
  });
  useEffect(() => applyTheme(theme, invert), [theme, invert]);
  return [theme, setTheme];
}

/** The page's two preferences: ids shown, and the colour theme. */
export function Preferences({ theme, setTheme, className }: { theme: Theme; setTheme: (theme: Theme) => void; className?: string }) {
  const { showIds, setShowIds } = useDash();
  return (
    <div className={className}>
      <div className="flex items-center gap-3">
        <label className="flex cursor-pointer items-center gap-1.5">
          <Switch checked={showIds} onCheckedChange={setShowIds} aria-label="Show ids and digests" />
          <span className="label">Ids</span>
        </label>
        <ToggleGroup
          type="single"
          value={theme}
          onValueChange={(value) => value && setTheme(value as Theme)}
          aria-label="Colour theme"
          className="gap-0"
        >
          <ToggleGroupItem value="system" aria-label="Match the system" className="size-7 min-w-7 p-0">
            <Monitor className="size-3.5" />
          </ToggleGroupItem>
          <ToggleGroupItem value="light" aria-label="Light" className="size-7 min-w-7 p-0">
            <Sun className="size-3.5" />
          </ToggleGroupItem>
          <ToggleGroupItem value="dark" aria-label="Dark" className="size-7 min-w-7 p-0">
            <Moon className="size-3.5" />
          </ToggleGroupItem>
        </ToggleGroup>
      </div>
    </div>
  );
}

/** The theme as the person chose it, applied to the page; the sharing
 * view inverts it. */
export function usePageTheme(): [Theme, (theme: Theme) => void] {
  const route = useRoute();
  return useTheme(route === "share");
}
