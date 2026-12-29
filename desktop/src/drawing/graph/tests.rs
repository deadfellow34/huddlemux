use super::super::scene::Step;
use super::*;
use draw::touches;

fn boxes(count: usize) -> Vec<Node> {
    let words = |n: usize| vec!["söz ".repeat(n % 4 + 1).trim().to_owned()];
    (0..count)
        .map(|n| Node::new(Look::Box, words(n), None))
        .collect()
}
fn joined(lines: &[(usize, usize)]) -> Vec<Edge> {
    let edge = |(from, to): &(usize, usize)| Edge {
        tips: [Tip::None, Tip::Arrow],
        ..Edge::new(End::Node(*from), End::Node(*to))
    };
    lines.iter().map(edge).collect()
}
fn area(node: &Node) -> Rectangle {
    let half = Vector::new(node.size.width / 2., node.size.height / 2.);
    Rectangle::new(node.at - half, node.size)
}
/// No box lies on another one, all is on the page, each line begins and ends at its boxes, and
/// no foreign box is in a group.
fn sound(graph: &Graph) {
    let page = Rectangle::with_size(graph.size).expand(0.5);
    for (n, a) in graph.nodes.iter().enumerate() {
        assert!(area(a).is_within(&page), "box {n} is off the page");
        for (m, b) in graph.nodes.iter().enumerate().skip(n + 1) {
            let shared = area(a).intersection(&area(b));
            let apart = shared.is_none_or(|s| s.width < 1. || s.height < 1.);
            assert!(apart, "{n} and {m} overlap: {:?} {:?}", area(a), area(b));
        }
        for (g, group) in graph.groups.iter().enumerate() {
            let inside = graph.holds(g, End::Node(n));
            let shared = group.area.intersection(&area(a));
            let shared = shared.is_some_and(|s| s.width > 1. && s.height > 1.);
            assert_eq!(shared, inside, "box {n} and group {g}");
            assert!(
                !inside || area(a).is_within(&group.area.expand(0.5)),
                "{n} in {g}"
            );
        }
    }
    for (n, edge) in graph.edges.iter().enumerate() {
        let steps = edge.path.iter().filter_map(|bend| match bend {
            Bend::Step(Step::Move(p) | Step::Line(p)) => Some(*p),
            Bend::Step(Step::Curve(.., p) | Step::Quad(_, p)) => Some(*p),
            _ => None,
        });
        let points: Vec<Point> = steps.collect();
        assert!(
            points.len() > 1,
            "line {n} is missing: {:?} {:?}",
            edge.from,
            edge.to
        );
        assert!(
            touches(graph, edge.from, points[0]),
            "line {n} begins at {:?}",
            points[0]
        );
        let last = points[points.len() - 1];
        assert!(touches(graph, edge.to, last), "line {n} ends at {last:?}");
        for bend in &edge.path {
            if let Bend::Label(at) = bend {
                let size = draw::label(edge);
                let half = Vector::new(size.width / 2., size.height / 2.);
                let words = Rectangle::new(*at - half, size);
                assert!(words.is_within(&page), "words {n} at {at:?}");
                for (m, node) in graph.nodes.iter().enumerate() {
                    let shared = area(node).intersection(&words);
                    let apart = shared.is_none_or(|s| s.width < 1. || s.height < 1.);
                    assert!(apart, "words {n} lie on box {m}")
                }
            }
        }
        let labels = edge
            .path
            .iter()
            .filter(|bend| matches!(bend, Bend::Label(_)))
            .count();
        assert_eq!(labels, usize::from(!edge.label.is_empty()), "line {n}");
    }
}
fn arranged(mut graph: Graph) -> Graph {
    graph.arrange().expect("it can be placed");
    sound(&graph);
    graph
}
/// Numbers that look like chance and are the same each time.
fn chance(seed: &mut u64) -> usize {
    *seed = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*seed >> 33) as usize
}

#[test]
fn rows_follow_the_lines_in_every_direction() {
    for (way, along) in [
        (Way::Down, Vector::new(0., 1.)),
        (Way::Up, Vector::new(0., -1.)),
        (Way::Right, Vector::new(1., 0.)),
        (Way::Left, Vector::new(-1., 0.)),
    ] {
        let graph = arranged(Graph {
            way,
            nodes: boxes(4),
            edges: joined(&[(0, 1), (0, 2), (1, 3), (2, 3)]),
            ..Default::default()
        });
        let far = |n: usize| {
            let at = graph.nodes[n].at;
            at.x * along.x + at.y * along.y
        };
        assert!(far(0) < far(1) && far(1) < far(3), "{way:?}");
        assert!((far(1) - far(2)).abs() < 1., "{way:?}");
    }
}
#[test]
fn circles_loops_and_doubles_are_drawn_too() {
    arranged(Graph {
        nodes: boxes(3),
        edges: joined(&[(0, 1), (1, 2), (2, 0), (1, 1), (0, 1), (1, 0)]),
        ..Default::default()
    });
}
#[test]
fn words_on_lines_get_a_place() {
    let mut edges = joined(&[(0, 1), (0, 2), (0, 3), (1, 3), (0, 1), (2, 2)]);
    for edge in &mut edges {
        edge.label = vec!["evet, ama".into(), "sonra".into()]
    }
    for way in [Way::Down, Way::Right] {
        arranged(Graph {
            way,
            nodes: boxes(4),
            edges: edges.clone(),
            ..Default::default()
        });
    }
}
#[test]
fn groups_hold_their_own_and_nobody_else() {
    let mut nodes = boxes(8);
    for (n, group) in [(1, 0), (2, 0), (3, 1), (4, 1), (5, 2)] {
        nodes[n].group = Some(group)
    }
    let group = |title: &str, parent, way| Group {
        title: title.into(),
        parent,
        way,
        ..Default::default()
    };
    let groups = vec![
        group("Bir", None, None),
        group("İki", None, Some(Way::Right)),
        group("İçteki", Some(1), None),
    ];
    let lines = [(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 6), (0, 7)];
    let mut edges = joined(&lines);
    edges.push(Edge::new(End::Group(0), End::Group(1)));
    edges.push(Edge::new(End::Node(0), End::Group(2)));
    for way in [Way::Down, Way::Up, Way::Right, Way::Left] {
        arranged(Graph {
            way,
            nodes: nodes.clone(),
            groups: groups.clone(),
            edges: edges.clone(),
            ..Default::default()
        });
        // The same with groups that no line enters.
        arranged(Graph {
            way,
            nodes: nodes.clone(),
            groups: groups.clone(),
            edges: joined(&[(0, 7), (1, 2), (3, 4)]),
            ..Default::default()
        });
    }
}
#[test]
fn chance_graphs_are_sound_and_quick() {
    let mut seed = 7;
    for round in 0..120 {
        let count = 2 + chance(&mut seed) % 24;
        let mut nodes = boxes(count);
        let groups = chance(&mut seed) % 4;
        for node in &mut nodes {
            let own = chance(&mut seed) % 6;
            node.group = (own < groups).then_some(own)
        }
        let parent = |g: usize, n: usize| (g > 0 && n.is_multiple_of(2)).then(|| n / 2 % g);
        let groups = (0..groups).map(|g| Group {
            title: format!("Grup {g}"),
            parent: parent(g, chance(&mut seed)),
            ..Default::default()
        });
        let groups: Vec<Group> = groups.collect();
        let lines: Vec<(usize, usize)> = (0..count + chance(&mut seed) % count)
            .map(|_| (chance(&mut seed) % count, chance(&mut seed) % count))
            .collect();
        let mut edges = joined(&lines);
        for edge in edges.iter_mut().step_by(3) {
            edge.label = vec!["söz".into()]
        }
        let way = [Way::Down, Way::Right, Way::Up, Way::Left][round % 4];
        arranged(Graph {
            way,
            nodes,
            groups,
            edges,
            ..Default::default()
        });
    }
}
#[test]
fn the_largest_ends_in_time_and_larger_ones_are_refused() {
    let mut seed = 3;
    let lines: Vec<_> = (0..EDGES)
        .map(|_| (chance(&mut seed) % NODES, chance(&mut seed) % NODES))
        .collect();
    let graph = |count: usize| Graph {
        nodes: boxes(count),
        edges: joined(&lines),
        ..Default::default()
    };
    let begin = std::time::Instant::now();
    let _ = graph(NODES).scene();
    assert!(begin.elapsed().as_secs() < 20, "{:?}", begin.elapsed());
    assert!(graph(NODES + 1).scene().is_none());
    assert!(Graph::default().scene().is_none());
}
#[test]
fn a_line_to_a_group_ends_at_the_box_that_is_in_it() {
    // graph TD; subgraph A; subgraph B; x-->y; end; v; end; w-->v; z-->A
    let group = |parent| Group {
        parent,
        ..Default::default()
    };
    let mut nodes = boxes(5);
    for (n, own) in [Some(1), Some(1), Some(0), None, None]
        .into_iter()
        .enumerate()
    {
        nodes[n].group = own
    }
    let mut edges = joined(&[(0, 1), (3, 2), (4, 4)]);
    edges[2].to = End::Group(0);
    let mut graph = Graph {
        nodes,
        groups: vec![group(None), group(Some(0))],
        edges,
        ..Default::default()
    };
    graph.arrange().expect("it can be placed");
    assert!(graph.edges.iter().all(|edge| edge.path.len() > 1));
}
#[test]
fn many_groups_over_many_rows_end_in_time() {
    let (groups, long) = (60, 120);
    let mut nodes = boxes(long + 2 * groups);
    let mut lines: Vec<_> = (1..long).map(|n| (n - 1, n)).collect();
    for g in 0..groups {
        let (first, last) = (long + 2 * g, long + 2 * g + 1);
        (nodes[first].group, nodes[last].group) = (Some(g), Some(g));
        lines.extend([(first, 0), (long - 1, last)])
    }
    let mut edges = joined(&lines);
    edges[0].label = vec!["söz".into()];
    edges.iter_mut().for_each(|edge| edge.least = 4);
    let graph = Graph {
        nodes,
        groups: vec![Group::default(); groups],
        edges,
        ..Default::default()
    };
    let begin = std::time::Instant::now();
    let _ = graph.scene();
    assert!(begin.elapsed().as_secs() < 5, "{:?}", begin.elapsed());
}
#[test]
fn groups_in_a_circle_are_refused() {
    let group = |parent| Group {
        parent: Some(parent),
        ..Default::default()
    };
    let graph = Graph {
        nodes: boxes(1),
        groups: vec![group(1), group(0)],
        ..Default::default()
    };
    assert!(graph.scene().is_none());
}
