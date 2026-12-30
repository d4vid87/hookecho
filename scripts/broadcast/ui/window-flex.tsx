// The viewers own their controls and renderers. FlexLayout owns only geometry.
// Save a bounded tree of identifiers and proportions, never HTML or runtime data.
import { useLayoutEffect, useRef } from 'react';
import { createRoot } from 'react-dom/client';
import { flushSync } from 'react-dom';
import { Actions, DockLocation, Layout, Model, TabNode, type IJsonRowNode, type IJsonTabSetNode } from 'flexlayout-react';
import { touchDock } from './touch-dock';
import dark from 'flexlayout-react/style/dark.css';
import skin from './window-flex.css';

type Branch = { w: number; children: Branch[] } | { w: number; tabs: string[]; selected: number };
type Elements = Record<string, HTMLElement>;

function Slot({ element, id }: { element: HTMLElement; id: string }) {
  const host = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const mark = document.createComment(id);
    element.before(mark);
    host.current!.append(element);
    return () => { mark.replaceWith(element); };
  }, [element, id]);
  return <div className="wf-slot" data-window={id} ref={host} />;
}

function snapshot(node: IJsonRowNode | IJsonTabSetNode): Branch {
  const w = node.weight ?? 100;
  if (node.type === 'row') return { w, children: node.children!.map(snapshot) };
  return { w, tabs: node.children!.map(t => t.id!), selected: (node as IJsonTabSetNode).selected ?? 0 };
}

export function mountWindow(
  host: HTMLElement, elements: Elements, labels: Record<string,string>, tree: Branch,
  editing: boolean, change: (value: Branch) => void, fixed: string[] = [],
  onSelected?: (ids: string[]) => void,
  options: { lockStage?: boolean; inspector?: 'side' | 'bottom' } = {},
) {
  const missing = new Set(Object.keys(elements));
  const maximize = !options.lockStage && fixed.length < 2;
  function unpack(node: Branch, depth = 0): IJsonRowNode | IJsonTabSetNode {
    const weight = node.w;
    if (depth > 16 || !Number.isFinite(weight) || weight <= 0 || weight > 1e6) throw Error('Invalid split');
    if ('children' in node && node.children.length)
      return { type: 'row', weight, children: node.children!.map(n => unpack(n, depth + 1)) };
    if (!depth || !('tabs' in node) || !Number.isInteger(node.selected) ||
        node.selected < 0 || node.selected >= node.tabs.length) throw Error('Invalid group');
    const monitor = node.tabs.some(id => fixed.includes(id));
    if (monitor && node.tabs.length !== 1) throw Error('Monitor must stay visible');
    return {
      type: 'tabset', weight, selected: node.selected, enableMaximize: maximize,
      enableTabStrip: editing || node.tabs.length > 1, enableDrag: editing,
      minWidth: monitor ? 155 : 98, minHeight: monitor ? 125 : 56,
      ...(!monitor && options.inspector === 'side' ? { minWidth: 280, maxWidth: 400 } : {}),
      ...(!monitor && options.inspector === 'bottom' ? { minHeight: 116 } : {}),
      children: node.tabs.map(id => {
        if (!missing.delete(id)) throw Error('Unknown or duplicate panel');
        return { type: 'tab', id, name: labels[id], component: id };
      }),
    };
  }
  const layout = unpack(tree);
  if (missing.size || layout.type !== 'row') throw Error('Incomplete workspace');
  const model = Model.fromJson({
    global: {
      // Empty groups should disappear when the last tab moves. The controls
      // themselves cannot be closed or moved out to another browser window.
      tabSetEnableClose: true, tabEnableClose: false, tabEnableFloat: false, tabEnablePopout: false, tabEnableRename: false, tabEnableDrag: editing,
      tabEnableRenderOnDemand: false, tabSetEnableCloseButton: false,
      tabSetEnableTabScrollbar: true, tabSetEnableMaximize: maximize,
      rootOrientationVertical: options.inspector === 'bottom',
    }, layout,
  });
  model.setOnAllowDrop((source, drop) => {
    const pinned = (n: typeof source) => fixed.includes(n.getId()) || n.getChildren().some(c => fixed.includes(c.getId()));
    return drop.location.getName() !== 'center' || (!pinned(source) && !pinned(drop.node));
  });
  const notify = () => onSelected?.(Object.keys(elements).filter(id => {
    const tab = model.getNodeById(id);
    return tab instanceof TabNode && tab.isSelected();
  }));
  const root = createRoot(host);
  const detach = editing ? touchDock(host) : undefined;
  host.className = 'wf-host' + (editing ? ' wf-edit' : '');
  flushSync(() => root.render(<>
    <style>{dark}</style><style>{skin}</style>
    <Layout model={model} realtimeResize supportsPopout={false}
      factory={node => <Slot element={elements[node.getId()]} id={node.getId()} />}
      onAction={a => editing || (options.inspector && a.type === Actions.ADJUST_WEIGHTS) ||
        [Actions.SELECT_TAB, Actions.SET_ACTIVE_TABSET, Actions.MAXIMIZE_TOGGLE].includes(a.type) ? a : undefined}
      onModelChange={(_, a) => {
        if ([Actions.SELECT_TAB, Actions.MOVE_NODE].includes(a.type)) notify();
        if ((editing || options.inspector) && !a.isAdjusting() && [Actions.MOVE_NODE, Actions.ADJUST_WEIGHTS, Actions.SELECT_TAB].includes(a.type))
          change(snapshot(model.toJson().layout));
      }}
    />
  </>));
  notify();
  return {
    move(id: string, edge: string) {
      const target = model.getNodeById(fixed[0])?.getParent();
      const direction = DockLocation.values.get(edge);
      if (editing && target && direction && direction !== DockLocation.CENTER &&
          !fixed.includes(id) && model.getNodeById(id) instanceof TabNode)
        model.doAction(Actions.moveNode(id, target.getId(), direction, -1, true));
    },
    select(id: string) {
      const node = model.getNodeById(id);
      if (node instanceof TabNode && !node.isSelected()) model.doAction(Actions.selectTab(id));
    },
    destroy() { detach?.(); flushSync(() => root.unmount()); host.remove(); },
  };
}
