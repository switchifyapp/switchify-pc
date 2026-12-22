import { useId, useRef } from "react";
import { Dialog } from "../ui/Dialog";
import { Button } from "../ui/controls";
import { ActionIcon } from "./ActionIcon";
import { choiceOpens, sameAction } from "./actions";
import type { CustomPanel, PanelAction, PanelChoice } from "../types";

type Option = { key: string; icon?: string; name: string; action: PanelAction; current: boolean };

/** Asks which panel a tile opens: one of the built-in panels and menus the
 *  backend lists, or one of the user's own panels other than this one. */
export function PanelChooser({ choices, customPanelIcon, panels, self, current, returnFocus, onChoose, onCancel }: {
  choices: PanelChoice[]; customPanelIcon?: string; panels: CustomPanel[]; self: string; current: PanelAction;
  returnFocus?: HTMLElement | null; onChoose: (action: PanelAction) => void; onCancel: () => void;
}) {
  const titleId = useId();
  const chosen = useRef<HTMLButtonElement>(null);
  const first = useRef<HTMLButtonElement>(null);
  const builtIn: Option[] = choices.map((choice) => ({ key: choice.id, icon: choice.icon, name: choice.name, action: choice.action, current: choiceOpens(choice, current) }));
  const own: Option[] = panels.filter((panel) => panel.id !== self).map((panel) => {
    const action: PanelAction = { type: "openCustomPanel", id: panel.id };
    return { key: `custom.${panel.id}`, name: panel.name, icon: customPanelIcon, action, current: sameAction(action, current) };
  });
  const all = [...builtIn, ...own];
  // Focus starts on the panel the tile opens now, or else the first choice.
  const focus = all.some((option) => option.current) ? chosen : first;
  const button = (option: Option) => <Button key={option.key} ref={option.current ? chosen : option === all[0] ? first : undefined} className="action-option" aria-pressed={option.current} onClick={() => onChoose(option.action)}><ActionIcon name={option.icon} />{option.name}</Button>;
  return <Dialog className="standard-dialog panel-chooser" aria-labelledby={titleId} initialFocus={focus} returnFocus={returnFocus} onEscape={onCancel}>
    <header><div><h2 id={titleId}>Open a panel</h2><p>Choose the panel or menu this tile opens.</p></div></header>
    <div className="action-list panel-chooser-list">
      <div className="action-group" role="group" aria-label="Built in"><h3>Built in</h3>
        {builtIn.length > 0 ? <div className="panel-chooser-grid">{builtIn.map(button)}</div> : <p className="panel-chooser-note">The built-in panels are loading.</p>}
      </div>
      <div className="action-group" role="group" aria-label="My panels"><h3>My panels</h3>
        {own.length > 0 ? <div className="panel-chooser-grid">{own.map(button)}</div> : <p className="panel-chooser-note">Panels you make show here.</p>}
      </div>
    </div>
    <footer><span /><Button className="secondary" onClick={onCancel}>Cancel</Button></footer>
  </Dialog>;
}
