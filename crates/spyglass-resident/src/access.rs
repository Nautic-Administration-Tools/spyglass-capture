//! Tells screen readers which controls a window has.
use crate::widgets::Control;
use accesskit::{Action, Node, NodeId, Rect, Role, Toggled, TreeId, TreeInfo, TreeUpdate};

const ROOT: NodeId = NodeId(0);

/// `scale` turns points into the pixels that AccessKit expects.
pub fn tree<T>(
    title: &str,
    controls: &[Control<T>],
    focus: Option<usize>,
    scale: f32,
) -> TreeUpdate {
    let id = |i: usize| NodeId(i as u64 + 1);
    let mut root = Node::new(Role::Window);
    root.set_label(title);
    root.set_children((0..controls.len()).map(id).collect::<Vec<_>>());
    let mut nodes = vec![(ROOT, root)];
    for (i, control) in controls.iter().enumerate() {
        let mut node = Node::new(Role::Button);
        node.set_label(control.name.as_str());
        node.add_action(Action::Click);
        if let Some(on) = control.selected {
            node.set_toggled(if on { Toggled::True } else { Toggled::False });
        }
        let (a, s) = (control.area, f64::from(scale));
        node.set_bounds(Rect {
            x0: f64::from(a.x) * s,
            y0: f64::from(a.y) * s,
            x1: f64::from(a.right()) * s,
            y1: f64::from(a.bottom()) * s,
        });
        nodes.push((id(i), node));
    }
    TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(ROOT)),
        tree_id: TreeId::ROOT,
        focus: focus.filter(|i| *i < controls.len()).map_or(ROOT, id),
    }
}

/// The control that a screen reader wants to press.
pub fn pressed(request: &accesskit::ActionRequest) -> Option<usize> {
    (request.action == Action::Click)
        .then(|| request.target_node.0.checked_sub(1))
        .flatten()
        .map(|i| i as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Area;

    #[test]
    fn every_control_has_a_name_and_can_be_pressed() {
        let control = |name: &str| Control {
            action: (),
            area: Area::new(10.0, 20.0, 30.0, 40.0),
            name: name.into(),
            selected: None,
        };
        let update = tree(
            "Overlay",
            &[control("Copy"), control("Close")],
            Some(1),
            1.5,
        );
        assert_eq!(update.nodes.len(), 3);
        assert_eq!(update.nodes[2].1.label(), Some("Close"));
        assert_eq!(update.nodes[1].1.bounds().unwrap().x1, 60.0);
        assert_eq!(update.focus, update.nodes[2].0);
    }
}
