import { useId, useRef } from "react";
import { Dialog } from "../ui/Dialog";
import { Button } from "../ui/controls";
import { sameAction } from "./actions";
import type { CustomPanel, PanelAction, PanelChoice } from "../types";

type Option = { key: string; name: string; action: PanelAction };

/** Asks which panel a tile opens: one of the built-in panels and menus the
 *  backend lists, or one of the user's own panels other than this one. */
export function PanelChooser({ choices, panels, self, current, returnFocus, onChoose, onCancel }: {
  choices: PanelChoice[]; panels: CustomPanel[]; self: string; current: PanelAction;
  returnFocus?: HTMLElement | null; onChoose: (action: PanelAction) => void; onCancel: () => void;
}) {
  const titleId = useId();
  const chosen = useRef<HTMLButtonElement>(null);
  const first = useRef<HTMLButtonElement>(null);
  const builtIn: Option[] = choices.map((choice) => ({ key: choice.id, name: choice.name, action: choice.action }));
  const own: Option[] = panels.filter((panel) => panel.id !== self).map((panel) => ({ key: `custom.${panel.id}`, name: panel.name, action: { type: "openCustomPanel", id: panel.id } }));
  const all = [...builtIn, ...own];
  // Focus starts on the panel the tile opens now, or else the first choice.
  const focus = all.some((option) => sameAction(option.action, current)) ? chosen : first;
  const button = (option: Option) => {
    const here = sameAction(option.action, current);
    return <Button key={option.key} ref={here ? chosen : option === all[0] ? first : undefined} className="action-option" aria-pressed={here} onClick={() => onChoose(option.action)}>{option.name}</Button>;
  };
  return <Dialog className="profile-dialog panel-chooser" aria-labelledby={titleId} initialFocus={focus} returnFocus={returnFocus} onEscape={onCancel}>
    <header><div><h2 id={titleId}>Open a panel</h2><p>Choose the panel or menu this tile opens.</p></div></header>
    <div className="action-list panel-chooser-list">
      <div className="action-group" role="group" aria-label="Built in"><h4>Built in</h4>
        {builtIn.length > 0 ? <div className="panel-chooser-grid">{builtIn.map(button)}</div> : <p className="panel-chooser-note">The built-in panels are loading.</p>}
      </div>
      <div className="action-group" role="group" aria-label="My panels"><h4>My panels</h4>
        {own.length > 0 ? <div className="panel-chooser-grid">{own.map(button)}</div> : <p className="panel-chooser-note">Panels you make show here.</p>}
      </div>
    </div>
    <footer><span /><Button className="secondary" onClick={onCancel}>Cancel</Button></footer>
  </Dialog>;
}
