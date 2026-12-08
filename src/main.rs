use macroquad::prelude::*;
use std::collections::HashSet;

const MAZE_WIDTH: usize = 13;
const MAZE_HEIGHT: usize = 13;
const CELL_SIZE: f32 = 2.0;
const VOXEL_SIZE: f32 = 1.0;
const WALL_LAYERS: usize = 3;
const WALL_THICKNESS: f32 = 0.18;
const CEILING_THICKNESS: f32 = 0.2;
const CEILING_Y: f32 = 3.1;
const WALK_SPEED: f32 = 4.2;
const SPRINT_SPEED: f32 = 7.0;
const MAX_SEED_CHARS: usize = 32;
const CREATOR_SEED: &str = "Xu Ruichen";
const BUILD_STEP: f32 = 0.025;
const BUILD_DROP_DURATION: f32 = 0.38;
const BUILD_DROP_HEIGHT: f32 = 9.0;
const BIT_REVEAL_INTERVAL: f32 = 0.018;
const ENCODING_SETTLE_TIME: f32 = 1.1;
const ALGORITHM_DURATION: f32 = 6.5;
const ALGORITHM_SPOTLIGHT_STEPS: usize = 5;
const ALGORITHM_SPOTLIGHT_DURATION: f32 = 3.5;
const BLUEPRINT_DURATION: f32 = 3.2;
type EdgeKey = ((i32, i32, i32), (i32, i32, i32));
const NORTH: usize = 0;
const EAST: usize = 1;
const SOUTH: usize = 2;
const WEST: usize = 3;
const DIRECTIONS: [(isize, isize, usize); 4] =
    [(0, -1, NORTH), (1, 0, EAST), (0, 1, SOUTH), (-1, 0, WEST)];

fn is_creator_seed(seed: &str) -> bool {
    seed == CREATOR_SEED
}

#[derive(Clone, Copy)]
struct Cell {
    open: [bool; 4],
}

#[derive(Clone, Copy)]
struct MazePiece {
    position: Vec3,
    size: Vec3,
    color: Color,
    outlined: bool,
    build_index: usize,
}

#[derive(Clone, Copy)]
struct BitDecision {
    edge_index: usize,
    bit_offset: usize,
    bit: u8,
    from: (usize, usize),
    to: (usize, usize),
    opened: bool,
    repaired: bool,
}

struct Maze {
    cells: Vec<Cell>,
    build_order: Vec<(usize, usize)>,
    layout: Vec<u8>,
    decisions: Vec<BitDecision>,
    pieces: Vec<MazePiece>,
}

impl Maze {
    fn cell(&self, x: usize, y: usize) -> &Cell {
        &self.cells[y * MAZE_WIDTH + x]
    }

    fn world_x(&self, x: usize) -> f32 {
        (x as f32 - MAZE_WIDTH as f32 / 2.0 + 0.5) * CELL_SIZE
    }

    fn world_z(&self, y: usize) -> f32 {
        (y as f32 - MAZE_HEIGHT as f32 / 2.0 + 0.5) * CELL_SIZE
    }

    fn grid_x(&self, x: usize) -> f32 {
        x as f32 - MAZE_WIDTH as f32
    }

    fn grid_z(&self, y: usize) -> f32 {
        y as f32 - MAZE_HEIGHT as f32
    }

    fn layout_at(&self, x: usize, y: usize) -> u8 {
        self.layout[y * (MAZE_WIDTH * 2 + 1) + x]
    }

    fn build_duration(&self) -> f32 {
        (self.build_order.len() + 1) as f32 * BUILD_STEP + BUILD_DROP_DURATION
    }
}

fn binary_bits(text: &str) -> Vec<u8> {
    text.as_bytes()
        .iter()
        .flat_map(|byte| (0..8).rev().map(move |bit| (*byte >> bit) & 1))
        .collect()
}

struct DisjointSet {
    parents: Vec<usize>,
    ranks: Vec<u8>,
}

impl DisjointSet {
    fn new(length: usize) -> Self {
        Self {
            parents: (0..length).collect(),
            ranks: vec![0; length],
        }
    }

    fn find(&mut self, value: usize) -> usize {
        if self.parents[value] != value {
            self.parents[value] = self.find(self.parents[value]);
        }
        self.parents[value]
    }

    fn join(&mut self, left: usize, right: usize) -> bool {
        let mut left_root = self.find(left);
        let mut right_root = self.find(right);
        if left_root == right_root {
            return false;
        }
        if self.ranks[left_root] < self.ranks[right_root] {
            std::mem::swap(&mut left_root, &mut right_root);
        }
        self.parents[right_root] = left_root;
        if self.ranks[left_root] == self.ranks[right_root] {
            self.ranks[left_root] += 1;
        }
        true
    }
}

fn generate_maze(seed: &str) -> Maze {
    generate_maze_from_bits(binary_bits(seed))
}

fn generate_maze_from_bits(mut seed_bits: Vec<u8>) -> Maze {
    if seed_bits.is_empty() {
        seed_bits.push(0);
    }
    let mut cells = vec![Cell { open: [false; 4] }; MAZE_WIDTH * MAZE_HEIGHT];
    let mut candidates =
        Vec::with_capacity(MAZE_HEIGHT * (MAZE_WIDTH - 1) + MAZE_WIDTH * (MAZE_HEIGHT - 1));
    for y in 0..MAZE_HEIGHT {
        for x in 0..MAZE_WIDTH {
            let from = (x, y);
            if x + 1 < MAZE_WIDTH {
                candidates.push((from, (x + 1, y), EAST));
            }
            if y + 1 < MAZE_HEIGHT {
                candidates.push((from, (x, y + 1), SOUTH));
            }
        }
    }

    let mut components = DisjointSet::new(cells.len());
    let mut decisions = Vec::with_capacity(candidates.len());
    let mut decision_by_edge = vec![None; candidates.len()];
    let mut accept_edge = |index: usize, repaired: bool, components: &mut DisjointSet| {
        let (from, to, direction) = candidates[index];
        let bit_offset = index % seed_bits.len();
        let bit = seed_bits[bit_offset];
        let from_index = from.1 * MAZE_WIDTH + from.0;
        let to_index = to.1 * MAZE_WIDTH + to.0;
        let opened = components.join(from_index, to_index);
        if opened {
            cells[from_index].open[direction] = true;
            cells[to_index].open[(direction + 2) % 4] = true;
        }
        decision_by_edge[index] = Some(decisions.len());
        decisions.push(BitDecision {
            edge_index: index,
            bit_offset,
            bit,
            from,
            to,
            opened,
            repaired: opened && repaired,
        });
    };

    for index in 0..candidates.len() {
        if seed_bits[index % seed_bits.len()] == 0 {
            accept_edge(index, false, &mut components);
        }
    }
    let mut repair_order: Vec<_> = (0..candidates.len()).collect();
    repair_order.sort_by_key(|&index| {
        let (from, _, direction) = candidates[index];
        (from.0, from.1, direction)
    });
    for index in repair_order {
        if seed_bits[index % seed_bits.len()] == 1 {
            accept_edge(index, true, &mut components);
        }
    }
    assert!(
        decision_by_edge.iter().all(Option::is_some),
        "every candidate edge must consume one seed bit"
    );

    let mut build_order = Vec::with_capacity(cells.len());
    let mut visited = vec![false; cells.len()];
    let mut queue = std::collections::VecDeque::from([(0_usize, 0_usize)]);
    visited[0] = true;
    let mut head = 0;
    while head < queue.len() {
        let (x, y) = queue[head];
        head += 1;
        build_order.push((x, y));
        for &(dx, dy, direction) in &DIRECTIONS {
            if !cells[y * MAZE_WIDTH + x].open[direction] {
                continue;
            }
            let next_x = x as isize + dx;
            let next_y = y as isize + dy;
            if next_x < 0
                || next_y < 0
                || next_x >= MAZE_WIDTH as isize
                || next_y >= MAZE_HEIGHT as isize
            {
                continue;
            }
            let next = (next_x as usize, next_y as usize);
            let next_index = next.1 * MAZE_WIDTH + next.0;
            if !visited[next_index] {
                visited[next_index] = true;
                queue.push_back(next);
            }
        }
    }
    assert_eq!(build_order.len(), cells.len(), "maze must be connected");

    let grid_width = MAZE_WIDTH * 2 + 1;
    let mut layout = vec![1; grid_width * (MAZE_HEIGHT * 2 + 1)];
    for y in 0..MAZE_HEIGHT {
        for x in 0..MAZE_WIDTH {
            layout[(y * 2 + 1) * grid_width + x * 2 + 1] = 0;
            for &(dx, dy, direction) in &DIRECTIONS {
                if cells[y * MAZE_WIDTH + x].open[direction] {
                    let passage_x = (x * 2 + 1) as isize + dx;
                    let passage_y = (y * 2 + 1) as isize + dy;
                    layout[passage_y as usize * grid_width + passage_x as usize] = 0;
                }
            }
        }
    }

    let mut maze = Maze {
        cells,
        build_order,
        layout,
        decisions,
        pieces: Vec::new(),
    };
    maze.pieces = build_pieces(&maze);
    maze
}

fn draw_maze(maze: &Maze) {
    draw_maze_pieces(&maze.pieces);
}

fn draw_animated_maze(maze: &Maze, elapsed: f32) {
    let mut visible_outlines = Vec::new();
    for piece in &maze.pieces {
        if let Some(position) = falling_position(*piece, elapsed) {
            draw_cube(position, piece.size, None, piece.color);
            visible_outlines.push((position, piece.size));
        }
    }

    let mut drawn_edges = HashSet::new();
    for (position, size) in visible_outlines {
        draw_unique_box_edges(position, size, &mut drawn_edges);
    }
}

fn build_pieces(maze: &Maze) -> Vec<MazePiece> {
    let grid_width = MAZE_WIDTH * 2 + 1;
    let grid_height = MAZE_HEIGHT * 2 + 1;
    let mut pieces = Vec::with_capacity(grid_width * grid_height * 2);
    let mut occupied_voxels = HashSet::new();
    let mut cell_build_indices = vec![0; maze.cells.len()];
    for (build_index, &(x, y)) in maze.build_order.iter().enumerate() {
        cell_build_indices[y * MAZE_WIDTH + x] = build_index;
    }

    for grid_z in 0..grid_height {
        for grid_x in 0..grid_width {
            let cell_x = (grid_x / 2).min(MAZE_WIDTH - 1);
            let cell_y = (grid_z / 2).min(MAZE_HEIGHT - 1);
            let build_index = cell_build_indices[cell_y * MAZE_WIDTH + cell_x];
            let color = if grid_x == MAZE_WIDTH * 2 - 1 && grid_z == MAZE_HEIGHT * 2 - 1 {
                Color::from_rgba(245, 245, 239, 255)
            } else if (grid_x + grid_z) % 2 == 0 {
                Color::from_rgba(224, 224, 218, 255)
            } else {
                Color::from_rgba(188, 188, 183, 255)
            };
            add_piece(
                &mut pieces,
                &mut occupied_voxels,
                vec3(maze.grid_x(grid_x), -VOXEL_SIZE / 2.0, maze.grid_z(grid_z)),
                vec3(VOXEL_SIZE, VOXEL_SIZE, VOXEL_SIZE),
                color,
                build_index,
            );
        }
    }

    for grid_x in 0..grid_width {
        for grid_z in 0..grid_height {
            if maze.layout_at(grid_x, grid_z) == 1 {
                let cell_x = (grid_x / 2).min(MAZE_WIDTH - 1);
                let cell_y = (grid_z / 2).min(MAZE_HEIGHT - 1);
                let build_index = cell_build_indices[cell_y * MAZE_WIDTH + cell_x];
                let x = maze.grid_x(grid_x);
                let z = maze.grid_z(grid_z);
                if grid_x % 2 == 0 && grid_z % 2 == 0 {
                    if node_has_x_wall(maze, grid_x, grid_z) {
                        add_wall_panel(
                            &mut pieces,
                            &mut occupied_voxels,
                            vec3(x, WALL_LAYERS as f32 / 2.0, z),
                            vec3(VOXEL_SIZE, WALL_LAYERS as f32, WALL_THICKNESS),
                            build_index,
                        );
                    }
                    if node_has_z_wall(maze, grid_x, grid_z) {
                        add_wall_panel(
                            &mut pieces,
                            &mut occupied_voxels,
                            vec3(x, WALL_LAYERS as f32 / 2.0, z),
                            vec3(WALL_THICKNESS, WALL_LAYERS as f32, VOXEL_SIZE),
                            build_index,
                        );
                    }
                } else if grid_z % 2 == 0 {
                    add_wall_panel(
                        &mut pieces,
                        &mut occupied_voxels,
                        vec3(x, WALL_LAYERS as f32 / 2.0, z),
                        vec3(VOXEL_SIZE, WALL_LAYERS as f32, WALL_THICKNESS),
                        build_index,
                    );
                } else {
                    add_wall_panel(
                        &mut pieces,
                        &mut occupied_voxels,
                        vec3(x, WALL_LAYERS as f32 / 2.0, z),
                        vec3(WALL_THICKNESS, WALL_LAYERS as f32, VOXEL_SIZE),
                        build_index,
                    );
                }
            }
        }
    }

    let ceiling_build_index = maze.build_order.len();
    for grid_z in 0..grid_height {
        for grid_x in 0..grid_width {
            let color = if (grid_x + grid_z) % 2 == 0 {
                Color::from_rgba(200, 200, 194, 255)
            } else {
                Color::from_rgba(174, 174, 169, 255)
            };
            add_piece(
                &mut pieces,
                &mut occupied_voxels,
                vec3(maze.grid_x(grid_x), CEILING_Y, maze.grid_z(grid_z)),
                vec3(VOXEL_SIZE, CEILING_THICKNESS, VOXEL_SIZE),
                color,
                ceiling_build_index,
            );
        }
    }

    pieces
}

fn add_wall_panel(
    pieces: &mut Vec<MazePiece>,
    occupied_voxels: &mut HashSet<(i32, i32, i32, i32, i32, i32)>,
    position: Vec3,
    size: Vec3,
    build_index: usize,
) {
    add_piece(
        pieces,
        occupied_voxels,
        position,
        size,
        Color::from_rgba(232, 232, 226, 255),
        build_index,
    );
}

fn node_has_x_wall(maze: &Maze, grid_x: usize, grid_z: usize) -> bool {
    (grid_x > 0 && maze.layout_at(grid_x - 1, grid_z) == 1)
        || (grid_x + 1 < MAZE_WIDTH * 2 + 1 && maze.layout_at(grid_x + 1, grid_z) == 1)
}

fn node_has_z_wall(maze: &Maze, grid_x: usize, grid_z: usize) -> bool {
    (grid_z > 0 && maze.layout_at(grid_x, grid_z - 1) == 1)
        || (grid_z + 1 < MAZE_HEIGHT * 2 + 1 && maze.layout_at(grid_x, grid_z + 1) == 1)
}

fn add_piece(
    pieces: &mut Vec<MazePiece>,
    occupied_voxels: &mut HashSet<(i32, i32, i32, i32, i32, i32)>,
    position: Vec3,
    size: Vec3,
    color: Color,
    build_index: usize,
) {
    let position_key = point_key(position);
    let size_key = point_key(size);
    if !occupied_voxels.insert((
        position_key.0,
        position_key.1,
        position_key.2,
        size_key.0,
        size_key.1,
        size_key.2,
    )) {
        return;
    }
    pieces.push(MazePiece {
        position,
        size,
        color,
        outlined: true,
        build_index,
    });
}

fn falling_position(piece: MazePiece, elapsed: f32) -> Option<Vec3> {
    let age = elapsed - piece.build_index as f32 * BUILD_STEP;
    if age < 0.0 {
        return None;
    }
    let progress = (age / BUILD_DROP_DURATION).clamp(0.0, 1.0);
    let mut position = piece.position;
    position.y += BUILD_DROP_HEIGHT * (1.0 - progress).powi(3);
    Some(position)
}

fn draw_maze_pieces(pieces: &[MazePiece]) {
    let mut visible_outlines = Vec::new();
    for piece in pieces {
        draw_cube(piece.position, piece.size, None, piece.color);
        if piece.outlined {
            visible_outlines.push((piece.position, piece.size));
        }
    }

    let mut drawn_edges = HashSet::new();
    for (position, size) in visible_outlines {
        draw_unique_box_edges(position, size, &mut drawn_edges);
    }
}

fn draw_build_overlay(elapsed: f32, duration: f32, completed_blocks: usize, total_blocks: usize) {
    let progress = (elapsed / duration).clamp(0.0, 1.0);
    let panel_x = 28.0;
    let panel_y = screen_height() - 112.0;
    let panel_width = 390.0;
    draw_rectangle(
        panel_x,
        panel_y,
        panel_width,
        82.0,
        Color::from_rgba(7, 7, 8, 225),
    );
    draw_rectangle_lines(
        panel_x,
        panel_y,
        panel_width,
        82.0,
        1.0,
        Color::from_rgba(127, 127, 122, 255),
    );
    draw_text(
        "ASSEMBLING YOUR MAZE",
        panel_x + 16.0,
        panel_y + 27.0,
        15.0,
        Color::from_rgba(242, 242, 236, 255),
    );
    draw_text(
        &format!("{:04} / {:04} BLOCKS", completed_blocks, total_blocks),
        panel_x + 16.0,
        panel_y + 51.0,
        12.0,
        Color::from_rgba(171, 171, 166, 255),
    );
    let bar_x = panel_x + 16.0;
    let bar_y = panel_y + 62.0;
    let bar_width = panel_width - 32.0;
    draw_rectangle(
        bar_x,
        bar_y,
        bar_width,
        5.0,
        Color::from_rgba(55, 55, 55, 255),
    );
    draw_rectangle(
        bar_x,
        bar_y,
        bar_width * progress,
        5.0,
        Color::from_rgba(238, 238, 232, 255),
    );
}

fn draw_analysis_frame(
    step: &str,
    title: &str,
    subtitle: &str,
    elapsed: f32,
    duration: f32,
) -> bool {
    clear_background(Color::from_rgba(9, 9, 10, 255));
    draw_text(
        "BINARY MAZE  /  SEED ANALYSIS",
        42.0,
        42.0,
        14.0,
        Color::from_rgba(164, 164, 159, 255),
    );
    draw_text(step, 42.0, 75.0, 13.0, Color::from_rgba(205, 205, 199, 255));
    draw_text(
        title,
        42.0,
        119.0,
        32.0,
        Color::from_rgba(242, 242, 236, 255),
    );
    draw_text(
        subtitle,
        42.0,
        148.0,
        15.0,
        Color::from_rgba(164, 164, 159, 255),
    );
    let progress = (elapsed / duration).clamp(0.0, 1.0);
    let bar_width = screen_width() - 84.0;
    draw_rectangle(
        42.0,
        screen_height() - 35.0,
        bar_width,
        3.0,
        Color::from_rgba(57, 57, 57, 255),
    );
    draw_rectangle(
        42.0,
        screen_height() - 35.0,
        bar_width * progress,
        3.0,
        Color::from_rgba(239, 239, 233, 255),
    );
    let mouse = mouse_position();
    draw_button(
        Rect::new(screen_width() - 176.0, 28.0, 132.0, 40.0),
        "SKIP  /  SPACE",
        vec2(mouse.0, mouse.1),
        true,
    ) || is_key_pressed(KeyCode::Space)
}

fn encoding_duration(seed: &str) -> f32 {
    seed.len() as f32 * 8.0 * BIT_REVEAL_INTERVAL + ENCODING_SETTLE_TIME
}

fn draw_encoding_stage(seed: &str, elapsed: f32) -> bool {
    let duration = encoding_duration(seed);
    let skip = draw_analysis_frame(
        "01  /  03     UTF-8 ENCODING",
        "TEXT  ->  BINARY",
        "Each character becomes UTF-8 bytes, revealed one bit at a time.",
        elapsed,
        duration,
    );
    let bytes = seed.as_bytes();
    let total_bits = bytes.len() * 8;
    let revealed = ((elapsed / BIT_REVEAL_INTERVAL) as usize).min(total_bits);
    let panel_width = 760.0_f32.min(screen_width() - 80.0);
    let panel_x = (screen_width() - panel_width) / 2.0;
    let panel_y = 190.0;
    draw_rectangle(
        panel_x,
        panel_y,
        panel_width,
        430.0,
        Color::from_rgba(17, 17, 18, 255),
    );
    draw_rectangle_lines(
        panel_x,
        panel_y,
        panel_width,
        430.0,
        1.0,
        Color::from_rgba(74, 74, 70, 255),
    );
    draw_text(
        &format!(
            "SOURCE STRING   {} CHARACTERS     /     {} UTF-8 BYTES",
            seed.chars().count(),
            bytes.len()
        ),
        panel_x + 24.0,
        panel_y + 34.0,
        13.0,
        Color::from_rgba(184, 184, 179, 255),
    );

    let byte_index = revealed.saturating_sub(1) / 8;
    let current_bit = revealed.saturating_sub(1) % 8;
    let byte_value = bytes.get(byte_index).copied().unwrap_or_default();
    draw_text(
        &format!(
            "BYTE  {:03} / {:03}       HEX  0x{:02X}       BIT  {} / 8",
            byte_index + usize::from(revealed > 0),
            bytes.len(),
            byte_value,
            current_bit + usize::from(revealed > 0)
        ),
        panel_x + 24.0,
        panel_y + 68.0,
        14.0,
        Color::from_rgba(240, 240, 234, 255),
    );

    let bit_width = 32.0;
    let bit_height = 32.0;
    let gap_x = 5.0;
    let gap_y = 5.0;
    let columns = 16;
    let rows = 8;
    let grid_width = columns as f32 * bit_width + (columns - 1) as f32 * gap_x + 7.0;
    let grid_x = panel_x + (panel_width - grid_width) / 2.0;
    let grid_y = panel_y + 94.0;
    let first_bit = revealed.saturating_sub(columns * rows);
    for slot in 0..columns * rows {
        let bit_index = first_bit + slot;
        let row = slot / columns;
        let column = slot % columns;
        let x = grid_x + column as f32 * (bit_width + gap_x) + if column >= 8 { 7.0 } else { 0.0 };
        let y = grid_y + row as f32 * (bit_height + gap_y);
        let visible = bit_index < revealed;
        let bit = if visible {
            (bytes[bit_index / 8] >> (7 - bit_index % 8)) & 1
        } else {
            0
        };
        let is_current = visible && bit_index + 1 == revealed;
        let background = if !visible {
            Color::from_rgba(29, 29, 30, 255)
        } else if bit == 1 {
            Color::from_rgba(226, 226, 220, 255)
        } else {
            Color::from_rgba(77, 77, 75, 255)
        };
        draw_rectangle(x, y, bit_width, bit_height, background);
        draw_rectangle_lines(
            x,
            y,
            bit_width,
            bit_height,
            if is_current { 2.0 } else { 1.0 },
            if is_current {
                WHITE
            } else {
                Color::from_rgba(92, 92, 89, 255)
            },
        );
        if visible {
            let label = bit.to_string();
            let measured = measure_text(&label, None, 21, 1.0);
            draw_text(
                &label,
                x + (bit_width - measured.width) / 2.0,
                y + 28.0,
                21.0,
                if bit == 1 {
                    Color::from_rgba(12, 12, 12, 255)
                } else {
                    Color::from_rgba(245, 245, 240, 255)
                },
            );
        }
    }

    draw_text(
        "0",
        panel_x + 26.0,
        panel_y + 408.0,
        12.0,
        Color::from_rgba(171, 171, 166, 255),
    );
    draw_text(
        "1",
        panel_x + 53.0,
        panel_y + 408.0,
        12.0,
        Color::from_rgba(235, 235, 229, 255),
    );
    draw_text(
        &format!("{:04} / {:04} BITS", revealed, total_bits),
        panel_x + panel_width - 158.0,
        panel_y + 408.0,
        12.0,
        Color::from_rgba(203, 203, 197, 255),
    );
    skip
}

fn algorithm_revealed(elapsed: f32, total: usize) -> usize {
    let spotlight_steps = ALGORITHM_SPOTLIGHT_STEPS.min(total);
    if elapsed < ALGORITHM_SPOTLIGHT_DURATION {
        return ((elapsed / ALGORITHM_SPOTLIGHT_DURATION) * spotlight_steps as f32) as usize;
    }

    let remaining = total - spotlight_steps;
    let fill_progress = ((elapsed - ALGORITHM_SPOTLIGHT_DURATION)
        / (ALGORITHM_DURATION - ALGORITHM_SPOTLIGHT_DURATION))
        .clamp(0.0, 1.0);
    spotlight_steps + (fill_progress * remaining as f32) as usize
}

fn draw_algorithm_stage(maze: &Maze, elapsed: f32) -> bool {
    let skip = draw_analysis_frame(
        "02  /  03     ALGORITHM VISUALIZATION",
        "BITS DRAW THE WALLS",
        "Each seed bit controls one room-to-room edge: 0 prefers an opening, 1 prefers a wall. A spanning-tree pass keeps every room connected.",
        elapsed,
        ALGORITHM_DURATION,
    );

    let revealed = algorithm_revealed(elapsed, maze.decisions.len());
    let grid_width = MAZE_WIDTH * 2 + 1;
    let grid_height = MAZE_HEIGHT * 2 + 1;
    let cell_size = 22.0_f32
        .min((screen_height() - 300.0) / grid_height as f32)
        .min((screen_width() - 460.0) / grid_width as f32);
    let map_size = cell_size * grid_width as f32;
    let map_x = (screen_width() - map_size) / 2.0 - 100.0;
    let map_y = (screen_height() - map_size) / 2.0 + 34.0;
    let mut carved = vec![false; grid_width * grid_height];
    let active = revealed
        .checked_sub(1)
        .and_then(|index| maze.decisions.get(index));
    for y in 0..MAZE_HEIGHT {
        for x in 0..MAZE_WIDTH {
            carved[(y * 2 + 1) * grid_width + x * 2 + 1] = true;
        }
    }
    for decision in maze.decisions.iter().take(revealed) {
        if !decision.opened {
            continue;
        }
        let from_x = decision.from.0 * 2 + 1;
        let from_y = decision.from.1 * 2 + 1;
        let to_x = decision.to.0 * 2 + 1;
        let to_y = decision.to.1 * 2 + 1;
        carved[from_y * grid_width + from_x] = true;
        carved[to_y * grid_width + to_x] = true;
        let passage_x = (from_x + to_x) / 2;
        let passage_y = (from_y + to_y) / 2;
        carved[passage_y * grid_width + passage_x] = true;
    }

    draw_rectangle(
        map_x - 18.0,
        map_y - 18.0,
        map_size + 36.0,
        map_size + 36.0,
        Color::from_rgba(17, 17, 18, 255),
    );
    draw_rectangle_lines(
        map_x - 18.0,
        map_y - 18.0,
        map_size + 36.0,
        map_size + 36.0,
        1.0,
        Color::from_rgba(76, 76, 72, 255),
    );
    for grid_y in 0..grid_height {
        for grid_x in 0..grid_width {
            let index = grid_y * grid_width + grid_x;
            let is_open = carved[index];
            let active_mark = active
                .map(|decision| {
                    let from_x = decision.from.0 * 2 + 1;
                    let from_y = decision.from.1 * 2 + 1;
                    let to_x = decision.to.0 * 2 + 1;
                    let to_y = decision.to.1 * 2 + 1;
                    if index == from_y * grid_width + from_x {
                        1
                    } else if index == ((from_y + to_y) / 2) * grid_width + (from_x + to_x) / 2 {
                        2
                    } else if index == to_y * grid_width + to_x {
                        3
                    } else {
                        0
                    }
                })
                .unwrap_or(0);
            let left = map_x + grid_x as f32 * cell_size;
            let top = map_y + grid_y as f32 * cell_size;
            draw_rectangle(
                left + 0.5,
                top + 0.5,
                cell_size - 1.0,
                cell_size - 1.0,
                if active_mark == 1 {
                    Color::from_rgba(86, 86, 83, 255)
                } else if active_mark == 2 {
                    if active.is_some_and(|decision| decision.opened) {
                        Color::from_rgba(136, 136, 131, 255)
                    } else {
                        Color::from_rgba(245, 245, 239, 255)
                    }
                } else if active_mark == 3 {
                    Color::from_rgba(245, 245, 239, 255)
                } else if is_open {
                    Color::from_rgba(24, 24, 25, 255)
                } else {
                    Color::from_rgba(231, 231, 225, 255)
                },
            );
            if active_mark > 0 {
                draw_rectangle_lines(
                    left + 1.0,
                    top + 1.0,
                    cell_size - 2.0,
                    cell_size - 2.0,
                    2.0,
                    if active_mark == 3 {
                        Color::from_rgba(12, 12, 12, 255)
                    } else {
                        Color::from_rgba(245, 245, 239, 255)
                    },
                );
            }
            if cell_size >= 12.0 {
                draw_text(
                    match active_mark {
                        1 => "S",
                        2 if active.is_some_and(|decision| decision.opened) => ">",
                        2 => "1",
                        3 => "T",
                        _ if is_open => "0",
                        _ => "1",
                    },
                    left + cell_size * 0.29,
                    top + cell_size * 0.72,
                    (cell_size * 0.58).max(8.0),
                    if active_mark == 3 {
                        Color::from_rgba(12, 12, 12, 255)
                    } else if active_mark > 0 {
                        Color::from_rgba(245, 245, 239, 255)
                    } else if is_open {
                        Color::from_rgba(139, 139, 135, 255)
                    } else {
                        Color::from_rgba(52, 52, 52, 255)
                    },
                );
            }
        }
    }

    let info_x = map_x + map_size + 42.0;
    draw_text(
        "GRID RULE",
        info_x,
        map_y + 52.0,
        12.0,
        Color::from_rgba(159, 159, 154, 255),
    );
    draw_text(
        "1 = WALL",
        info_x,
        map_y + 80.0,
        14.0,
        Color::from_rgba(241, 241, 235, 255),
    );
    draw_text(
        "0 = OPEN SPACE",
        info_x,
        map_y + 103.0,
        14.0,
        Color::from_rgba(241, 241, 235, 255),
    );
    draw_text(
        "ONE SEED BIT CONTROLS ONE ROOM EDGE",
        info_x,
        map_y + 157.0,
        12.0,
        Color::from_rgba(159, 159, 154, 255),
    );
    if let Some(decision) = revealed
        .checked_sub(1)
        .and_then(|index| maze.decisions.get(index))
    {
        let direction_names = ["N", "E", "S", "W"];
        let delta = (
            decision.to.0 as isize - decision.from.0 as isize,
            decision.to.1 as isize - decision.from.1 as isize,
        );
        let selected = DIRECTIONS
            .iter()
            .position(|(dx, dy, _)| (*dx, *dy) == delta)
            .map(|index| direction_names[index])
            .unwrap_or("?");
        draw_text(
            &format!(
                "EDGE #{:03}: ({}, {}) -> ({}, {}) [{}]",
                decision.edge_index + 1,
                decision.from.0,
                decision.from.1,
                decision.to.0,
                decision.to.1,
                selected
            ),
            info_x,
            map_y + 181.0,
            12.0,
            Color::from_rgba(241, 241, 235, 255),
        );
        draw_rectangle(
            info_x,
            map_y + 198.0,
            31.0,
            27.0,
            Color::from_rgba(241, 241, 235, 255),
        );
        draw_text(
            &decision.bit.to_string(),
            info_x + 10.0,
            map_y + 218.0,
            17.0,
            Color::from_rgba(12, 12, 12, 255),
        );
        draw_text(
            &format!("SEED BIT @{:03}", decision.bit_offset),
            info_x + 39.0,
            map_y + 217.0,
            12.0,
            Color::from_rgba(241, 241, 235, 255),
        );
        draw_text(
            "0 = PREFER OPEN     1 = PREFER WALL",
            info_x,
            map_y + 249.0,
            11.0,
            Color::from_rgba(241, 241, 235, 255),
        );
        draw_text(
            "A 1-EDGE OPENS ONLY TO CONNECT COMPONENTS",
            info_x,
            map_y + 270.0,
            9.0,
            Color::from_rgba(159, 159, 154, 255),
        );
        let result = if decision.repaired {
            "1 -> OPEN (CONNECTIVITY REPAIR)"
        } else if decision.opened {
            "0 -> OPEN (NO LOOP)"
        } else if decision.bit == 0 {
            "0 -> WALL (LOOP AVOIDED)"
        } else {
            "1 -> WALL (PREFERRED)"
        };
        draw_text(
            result,
            info_x,
            map_y + 309.0,
            12.0,
            Color::from_rgba(241, 241, 235, 255),
        );
    } else {
        draw_text(
            "READ THIS EDGE'S SEED BIT",
            info_x,
            map_y + 217.0,
            13.0,
            Color::from_rgba(159, 159, 154, 255),
        );
    }
    draw_text(
        "0-EDGES FIRST; REJECT CYCLES",
        info_x,
        map_y + 350.0,
        12.0,
        Color::from_rgba(159, 159, 154, 255),
    );
    draw_text(
        "1-EDGES IN COLUMN ORDER JOIN REMAINING ROOMS",
        info_x,
        map_y + 373.0,
        10.0,
        Color::from_rgba(159, 159, 154, 255),
    );
    draw_text(
        "EDGES TESTED",
        info_x,
        map_y + 410.0,
        12.0,
        Color::from_rgba(159, 159, 154, 255),
    );
    draw_text(
        &format!("{:03} / {:03}", revealed, maze.decisions.len()),
        info_x,
        map_y + 437.0,
        22.0,
        Color::from_rgba(241, 241, 235, 255),
    );
    skip
}

fn draw_blueprint_stage(maze: &Maze, seed: &str, elapsed: f32) -> bool {
    let skip = draw_analysis_frame(
        "03  /  03     GENERATED FLOOR PLAN",
        "MAZE BLUEPRINT",
        "Review the connected route layout before the 3D voxel blocks are assembled.",
        elapsed,
        BLUEPRINT_DURATION,
    );
    let cell_size = 35.0_f32
        .min((screen_height() - 300.0) / MAZE_HEIGHT as f32)
        .min((screen_width() - 120.0) / MAZE_WIDTH as f32);
    let map_size = cell_size * MAZE_WIDTH as f32;
    let map_x = (screen_width() - map_size) / 2.0;
    let map_y = (screen_height() - map_size) / 2.0 + 36.0;
    draw_rectangle(
        map_x - 18.0,
        map_y - 18.0,
        map_size + 36.0,
        map_size + 36.0,
        Color::from_rgba(17, 17, 18, 255),
    );
    draw_rectangle_lines(
        map_x - 18.0,
        map_y - 18.0,
        map_size + 36.0,
        map_size + 36.0,
        1.0,
        Color::from_rgba(76, 76, 72, 255),
    );

    for y in 0..MAZE_HEIGHT {
        for x in 0..MAZE_WIDTH {
            let left = map_x + x as f32 * cell_size;
            let top = map_y + y as f32 * cell_size;
            draw_rectangle(
                left + 1.0,
                top + 1.0,
                cell_size - 2.0,
                cell_size - 2.0,
                if (x + y) % 2 == 0 {
                    Color::from_rgba(34, 34, 35, 255)
                } else {
                    Color::from_rgba(26, 26, 27, 255)
                },
            );
        }
    }

    let mut walls = Vec::new();
    for y in 0..MAZE_HEIGHT {
        for x in 0..MAZE_WIDTH {
            let cell = maze.cell(x, y);
            let left = map_x + x as f32 * cell_size;
            let top = map_y + y as f32 * cell_size;
            if !cell.open[NORTH] {
                walls.push((vec2(left, top), vec2(left + cell_size, top)));
            }
            if !cell.open[WEST] {
                walls.push((vec2(left, top), vec2(left, top + cell_size)));
            }
            if x + 1 == MAZE_WIDTH && !cell.open[EAST] {
                walls.push((
                    vec2(left + cell_size, top),
                    vec2(left + cell_size, top + cell_size),
                ));
            }
            if y + 1 == MAZE_HEIGHT && !cell.open[SOUTH] {
                walls.push((
                    vec2(left, top + cell_size),
                    vec2(left + cell_size, top + cell_size),
                ));
            }
        }
    }

    let revealed_walls =
        ((elapsed / (BLUEPRINT_DURATION * 0.55)).clamp(0.0, 1.0) * walls.len() as f32) as usize;
    for (index, (start, end)) in walls.into_iter().enumerate() {
        draw_line(
            start.x,
            start.y,
            end.x,
            end.y,
            3.0,
            if index < revealed_walls {
                Color::from_rgba(240, 240, 234, 255)
            } else {
                Color::from_rgba(57, 57, 57, 255)
            },
        );
    }

    let start_center = vec2(map_x + cell_size * 0.5, map_y + cell_size * 0.5);
    let exit_center = vec2(
        map_x + (MAZE_WIDTH as f32 - 0.5) * cell_size,
        map_y + (MAZE_HEIGHT as f32 - 0.5) * cell_size,
    );
    draw_circle(
        start_center.x,
        start_center.y,
        cell_size * 0.19,
        Color::from_rgba(245, 245, 239, 255),
    );
    draw_rectangle_lines(
        exit_center.x - cell_size * 0.22,
        exit_center.y - cell_size * 0.22,
        cell_size * 0.44,
        cell_size * 0.44,
        2.0,
        Color::from_rgba(245, 245, 239, 255),
    );

    draw_text(
        &format!(
            "SEED   {} CHARACTERS   /   {} UTF-8 BYTES",
            seed.chars().count(),
            seed.len()
        ),
        map_x,
        map_y + map_size + 52.0,
        14.0,
        Color::from_rgba(218, 218, 212, 255),
    );
    draw_text(
        "START  O",
        map_x + map_size - 205.0,
        map_y + map_size + 52.0,
        13.0,
        Color::from_rgba(190, 190, 184, 255),
    );
    draw_text(
        "EXIT  []",
        map_x + map_size - 110.0,
        map_y + map_size + 52.0,
        13.0,
        Color::from_rgba(190, 190, 184, 255),
    );
    skip
}

fn draw_unique_box_edges(position: Vec3, size: Vec3, drawn_edges: &mut HashSet<EdgeKey>) {
    for (start, end) in box_edges(position, size) {
        if drawn_edges.insert(edge_key(start, end)) {
            draw_line_3d(start, end, Color::from_rgba(0, 0, 0, 255));
        }
    }
}

fn box_edges(position: Vec3, size: Vec3) -> [(Vec3, Vec3); 12] {
    let half = size / 2.0;
    let corners = [
        vec3(
            position.x - half.x,
            position.y - half.y,
            position.z - half.z,
        ),
        vec3(
            position.x + half.x,
            position.y - half.y,
            position.z - half.z,
        ),
        vec3(
            position.x + half.x,
            position.y + half.y,
            position.z - half.z,
        ),
        vec3(
            position.x - half.x,
            position.y + half.y,
            position.z - half.z,
        ),
        vec3(
            position.x - half.x,
            position.y - half.y,
            position.z + half.z,
        ),
        vec3(
            position.x + half.x,
            position.y - half.y,
            position.z + half.z,
        ),
        vec3(
            position.x + half.x,
            position.y + half.y,
            position.z + half.z,
        ),
        vec3(
            position.x - half.x,
            position.y + half.y,
            position.z + half.z,
        ),
    ];
    let edges = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];

    edges.map(|(start, end)| (corners[start], corners[end]))
}

fn edge_key(start: Vec3, end: Vec3) -> EdgeKey {
    let start_key = point_key(start);
    let end_key = point_key(end);
    if start_key <= end_key {
        (start_key, end_key)
    } else {
        (end_key, start_key)
    }
}

fn point_key(point: Vec3) -> (i32, i32, i32) {
    (
        (point.x * 10_000.0).round() as i32,
        (point.y * 10_000.0).round() as i32,
        (point.z * 10_000.0).round() as i32,
    )
}

fn can_enter(maze: &Maze, from: (usize, usize), to: (usize, usize)) -> bool {
    if from == to {
        return true;
    }

    let (x, y) = from;
    let (next_x, next_y) = to;
    match (next_x as isize - x as isize, next_y as isize - y as isize) {
        (0, -1) => maze.cell(x, y).open[NORTH],
        (1, 0) => maze.cell(x, y).open[EAST],
        (0, 1) => maze.cell(x, y).open[SOUTH],
        (-1, 0) => maze.cell(x, y).open[WEST],
        _ => false,
    }
}

fn move_player(maze: &Maze, cell: &mut (usize, usize), x: &mut f32, z: &mut f32) {
    let to_cell = |position: f32, count: usize| -> Option<usize> {
        let index = ((position + count as f32 * CELL_SIZE / 2.0) / CELL_SIZE).floor() as isize;
        if index >= 0 && index < count as isize {
            Some(index as usize)
        } else {
            None
        }
    };

    if let Some(next_x) = to_cell(*x, MAZE_WIDTH) {
        let candidate = (next_x, cell.1);
        if can_enter(maze, *cell, candidate) {
            cell.0 = next_x;
        } else {
            *x = maze.world_x(cell.0).clamp(
                maze.world_x(cell.0) - CELL_SIZE / 2.0 + 0.12,
                maze.world_x(cell.0) + CELL_SIZE / 2.0 - 0.12,
            );
        }
    } else {
        *x = maze.world_x(cell.0);
    }

    if let Some(next_y) = to_cell(*z, MAZE_HEIGHT) {
        let candidate = (cell.0, next_y);
        if can_enter(maze, *cell, candidate) {
            cell.1 = next_y;
        } else {
            *z = maze.world_z(cell.1).clamp(
                maze.world_z(cell.1) - CELL_SIZE / 2.0 + 0.12,
                maze.world_z(cell.1) + CELL_SIZE / 2.0 - 0.12,
            );
        }
    } else {
        *z = maze.world_z(cell.1);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GameState {
    SeedEntry,
    Encoding,
    Algorithm,
    Blueprint,
    Generating,
    Playing,
    Paused,
    Won,
}

struct Player {
    cell: (usize, usize),
    x: f32,
    z: f32,
    yaw: f32,
    pitch: f32,
    elapsed: f32,
}

impl Player {
    fn at_start(maze: &Maze) -> Self {
        Self {
            cell: (0, 0),
            x: maze.world_x(0),
            z: maze.world_z(0),
            yaw: starting_yaw(maze),
            pitch: 0.0,
            elapsed: 0.0,
        }
    }

    fn reset(&mut self, maze: &Maze) {
        *self = Self::at_start(maze);
    }
}

fn starting_yaw(maze: &Maze) -> f32 {
    let open = maze.cell(0, 0).open;
    if open[SOUTH] {
        0.0
    } else if open[EAST] {
        std::f32::consts::FRAC_PI_2
    } else if open[NORTH] {
        std::f32::consts::PI
    } else if open[WEST] {
        -std::f32::consts::FRAC_PI_2
    } else {
        unreachable!("the connected maze start has an open path")
    }
}

fn draw_button(rect: Rect, label: &str, mouse: Vec2, enabled: bool) -> bool {
    let hovered = enabled && rect.contains(mouse);
    let background = if !enabled {
        Color::from_rgba(75, 75, 75, 255)
    } else if hovered {
        Color::from_rgba(225, 225, 220, 255)
    } else {
        Color::from_rgba(246, 246, 240, 255)
    };
    let foreground = if enabled {
        Color::from_rgba(12, 12, 12, 255)
    } else {
        Color::from_rgba(160, 160, 155, 255)
    };
    draw_rectangle(rect.x, rect.y, rect.w, rect.h, background);
    let text = measure_text(label, None, 19, 1.0);
    draw_text(
        label,
        rect.x + (rect.w - text.width) / 2.0,
        rect.y + rect.h / 2.0 + text.height / 3.0,
        19.0,
        foreground,
    );
    enabled && hovered && is_mouse_button_pressed(MouseButton::Left)
}

fn button_released_inside(rect: Rect, mouse: Vec2, enabled: bool, armed: &mut bool) -> bool {
    if is_mouse_button_pressed(MouseButton::Left) {
        *armed = enabled && rect.contains(mouse);
    }

    let clicked =
        *armed && enabled && is_mouse_button_released(MouseButton::Left) && rect.contains(mouse);
    if is_mouse_button_released(MouseButton::Left) {
        *armed = false;
    }
    clicked
}

fn draw_keycap(rect: Rect, label: &str) {
    draw_rectangle(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        Color::from_rgba(30, 30, 31, 255),
    );
    draw_rectangle_lines(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        1.0,
        Color::from_rgba(105, 105, 105, 255),
    );
    let text = measure_text(label, None, 13, 1.0);
    draw_text(
        label,
        rect.x + (rect.w - text.width) / 2.0,
        rect.y + rect.h / 2.0 + text.height / 3.0,
        13.0,
        Color::from_rgba(230, 230, 225, 255),
    );
}

fn draw_seed_entry(
    seed: &mut String,
    input_focused: &mut bool,
    generate_armed: &mut bool,
    mouse: Vec2,
) -> bool {
    let width = screen_width();
    let height = screen_height();
    draw_rectangle(0.0, 0.0, width, height, Color::from_rgba(0, 0, 0, 205));

    let panel_width = (width - 72.0).min(1040.0);
    let panel_height = (height - 72.0).min(600.0);
    let panel_x = (width - panel_width) / 2.0;
    let panel_y = (height - panel_height) / 2.0;
    let panel = Rect::new(panel_x, panel_y, panel_width, panel_height);
    draw_rectangle(
        panel.x,
        panel.y,
        panel.w,
        panel.h,
        Color::from_rgba(11, 11, 12, 255),
    );
    draw_rectangle_lines(
        panel.x,
        panel.y,
        panel.w,
        panel.h,
        1.0,
        Color::from_rgba(130, 130, 126, 255),
    );

    let left_width = panel_width * 0.39;
    draw_rectangle(
        panel_x + 1.0,
        panel_y + 1.0,
        left_width,
        panel_height - 2.0,
        Color::from_rgba(20, 20, 21, 255),
    );
    draw_line(
        panel_x + left_width,
        panel_y + 1.0,
        panel_x + left_width,
        panel_y + panel_height - 1.0,
        1.0,
        Color::from_rgba(65, 65, 65, 255),
    );

    let left_x = panel_x + 38.0;
    draw_text(
        "PROCEDURAL / EXPLORATION",
        left_x,
        panel_y + 48.0,
        13.0,
        Color::from_rgba(168, 168, 164, 255),
    );

    let logo_x = left_x;
    let logo_y = panel_y + 84.0;
    for row in 0..4 {
        for column in 0..4 {
            let bright = (row == 0 && column < 3)
                || (row == 1 && column == 2)
                || (row == 2 && column < 3)
                || (row == 3 && column == 0);
            let color = if bright {
                Color::from_rgba(238, 238, 232, 255)
            } else {
                Color::from_rgba(53, 53, 54, 255)
            };
            draw_rectangle(
                logo_x + column as f32 * 15.0,
                logo_y + row as f32 * 15.0,
                10.0,
                10.0,
                color,
            );
        }
    }

    draw_text(
        "BINARY",
        left_x,
        panel_y + 245.0,
        52.0,
        Color::from_rgba(238, 238, 232, 255),
    );
    draw_text(
        "MAZE",
        left_x,
        panel_y + 305.0,
        62.0,
        Color::from_rgba(238, 238, 232, 255),
    );
    draw_text(
        "ONE STRING. ONE WORLD.",
        left_x,
        panel_y + 344.0,
        14.0,
        Color::from_rgba(170, 170, 166, 255),
    );
    draw_line(
        left_x,
        panel_y + 372.0,
        panel_x + left_width - 36.0,
        panel_y + 372.0,
        1.0,
        Color::from_rgba(75, 75, 75, 255),
    );
    draw_text(
        "13 x 13   /   169 CELLS",
        left_x,
        panel_y + 408.0,
        13.0,
        Color::from_rgba(216, 216, 210, 255),
    );
    draw_text(
        "OPENGL   /   FIRST PERSON",
        left_x,
        panel_y + 434.0,
        13.0,
        Color::from_rgba(145, 145, 142, 255),
    );
    draw_text(
        "A new connected maze, every time.",
        left_x,
        panel_y + panel_height - 28.0,
        12.0,
        Color::from_rgba(130, 130, 126, 255),
    );

    let content_x = panel_x + left_width + 42.0;
    let content_width = panel_x + panel_width - content_x - 38.0;
    draw_text(
        "CREATE YOUR MAZE",
        content_x,
        panel_y + 76.0,
        28.0,
        Color::from_rgba(242, 242, 236, 255),
    );
    draw_text(
        "Enter any text. Its binary pattern shapes the maze.",
        content_x,
        panel_y + 108.0,
        14.0,
        Color::from_rgba(159, 159, 155, 255),
    );
    draw_text(
        "MAZE SEED",
        content_x,
        panel_y + 164.0,
        13.0,
        Color::from_rgba(208, 208, 202, 255),
    );

    let input_rect = Rect::new(content_x, panel_y + 178.0, content_width, 58.0);
    let clicked = is_mouse_button_pressed(MouseButton::Left);
    if clicked {
        *input_focused = input_rect.contains(mouse);
    }
    if *input_focused {
        while let Some(character) = get_char_pressed() {
            if !character.is_control() && seed.chars().count() < MAX_SEED_CHARS {
                seed.push(character);
            }
        }
        if is_key_pressed(KeyCode::Backspace) {
            seed.pop();
        }
    }

    draw_rectangle(
        input_rect.x,
        input_rect.y,
        input_rect.w,
        input_rect.h,
        Color::from_rgba(25, 25, 26, 255),
    );
    draw_rectangle_lines(
        input_rect.x,
        input_rect.y,
        input_rect.w,
        input_rect.h,
        if *input_focused { 2.0 } else { 1.0 },
        if *input_focused {
            Color::from_rgba(238, 238, 232, 255)
        } else {
            Color::from_rgba(105, 105, 102, 255)
        },
    );
    let displayed_seed = if seed.is_empty() {
        "Type your seed here..."
    } else {
        seed.as_str()
    };
    let input_color = if seed.is_empty() {
        Color::from_rgba(117, 117, 114, 255)
    } else {
        Color::from_rgba(245, 245, 240, 255)
    };
    draw_text(
        displayed_seed,
        input_rect.x + 17.0,
        input_rect.y + 36.0,
        20.0,
        input_color,
    );
    if *input_focused && (get_time() * 2.0).sin() > 0.0 {
        let text_width = measure_text(displayed_seed, None, 20, 1.0).width;
        let cursor_x = if seed.is_empty() {
            input_rect.x + 17.0
        } else {
            input_rect.x + 18.0 + text_width
        };
        draw_line(
            cursor_x,
            input_rect.y + 16.0,
            cursor_x,
            input_rect.y + 41.0,
            1.5,
            Color::from_rgba(245, 245, 240, 255),
        );
    }
    draw_text(
        "BACKSPACE TO EDIT",
        content_x,
        panel_y + 260.0,
        11.0,
        Color::from_rgba(133, 133, 129, 255),
    );
    draw_text(
        &format!("{}/{}", seed.chars().count(), MAX_SEED_CHARS),
        input_rect.x + input_rect.w - 50.0,
        panel_y + 260.0,
        11.0,
        Color::from_rgba(133, 133, 129, 255),
    );

    let button_rect = Rect::new(content_x, panel_y + 286.0, content_width, 58.0);
    let can_start = !seed.trim().is_empty();
    draw_button(button_rect, "GENERATE MAZE", mouse, can_start);
    let clicked_start = button_released_inside(button_rect, mouse, can_start, generate_armed);

    draw_text(
        "CONTROLS",
        content_x,
        panel_y + 400.0,
        12.0,
        Color::from_rgba(174, 174, 169, 255),
    );
    draw_keycap(Rect::new(content_x, panel_y + 418.0, 84.0, 30.0), "W A S D");
    draw_text(
        "MOVE",
        content_x + 94.0,
        panel_y + 438.0,
        11.0,
        Color::from_rgba(149, 149, 145, 255),
    );
    draw_keycap(
        Rect::new(content_x + 145.0, panel_y + 418.0, 82.0, 30.0),
        "MOUSE",
    );
    draw_text(
        "LOOK",
        content_x + 237.0,
        panel_y + 438.0,
        11.0,
        Color::from_rgba(149, 149, 145, 255),
    );
    draw_text(
        "SHIFT SPRINT     ESC PAUSE",
        content_x,
        panel_y + 478.0,
        12.0,
        Color::from_rgba(149, 149, 145, 255),
    );
    draw_text(
        "YOUR INPUT IS THE MAP.",
        content_x,
        panel_y + panel_height - 28.0,
        12.0,
        Color::from_rgba(208, 208, 202, 255),
    );

    clicked_start
}

fn draw_minimap(maze: &Maze, player_cell: (usize, usize)) {
    let x = screen_width() - 202.0;
    let y = 22.0;
    let size = 180.0;
    draw_rectangle(x, y, size, size, Color::from_rgba(8, 8, 9, 215));
    draw_rectangle_lines(x, y, size, size, 1.0, Color::from_rgba(120, 120, 116, 255));
    draw_text(
        "FIELD MAP",
        x + 12.0,
        y + 19.0,
        11.0,
        Color::from_rgba(197, 197, 191, 255),
    );

    let cell_size = 10.0;
    let map_x = x + 23.0;
    let map_y = y + 29.0;
    for row in 0..MAZE_HEIGHT {
        for column in 0..MAZE_WIDTH {
            let cell = maze.cell(column, row);
            let left = map_x + column as f32 * cell_size;
            let top = map_y + row as f32 * cell_size;
            let right = left + cell_size;
            let bottom = top + cell_size;
            let wall_color = Color::from_rgba(211, 211, 205, 255);
            if !cell.open[NORTH] {
                draw_line(left, top, right, top, 1.0, wall_color);
            }
            if !cell.open[WEST] {
                draw_line(left, top, left, bottom, 1.0, wall_color);
            }
            if column + 1 == MAZE_WIDTH && !cell.open[EAST] {
                draw_line(right, top, right, bottom, 1.0, wall_color);
            }
            if row + 1 == MAZE_HEIGHT && !cell.open[SOUTH] {
                draw_line(left, bottom, right, bottom, 1.0, wall_color);
            }
        }
    }

    let exit_x = map_x + (MAZE_WIDTH as f32 - 0.5) * cell_size;
    let exit_y = map_y + (MAZE_HEIGHT as f32 - 0.5) * cell_size;
    draw_rectangle_lines(
        exit_x - 3.0,
        exit_y - 3.0,
        6.0,
        6.0,
        1.0,
        Color::from_rgba(235, 235, 230, 255),
    );
    let player_x = map_x + (player_cell.0 as f32 + 0.5) * cell_size;
    let player_y = map_y + (player_cell.1 as f32 + 0.5) * cell_size;
    draw_circle(
        player_x,
        player_y,
        2.6,
        Color::from_rgba(255, 255, 250, 255),
    );
}

fn draw_hud(seed: &str, player: &Player, maze: &Maze) {
    draw_rectangle(20.0, 20.0, 300.0, 98.0, Color::from_rgba(8, 8, 9, 205));
    draw_rectangle_lines(
        20.0,
        20.0,
        300.0,
        98.0,
        1.0,
        Color::from_rgba(92, 92, 88, 255),
    );
    draw_text(
        "BINARY MAZE  /  EXPLORATION",
        34.0,
        45.0,
        15.0,
        Color::from_rgba(240, 240, 235, 255),
    );
    draw_text(
        &format!("SEED  {}", seed.chars().take(24).collect::<String>()),
        34.0,
        73.0,
        13.0,
        Color::from_rgba(164, 164, 160, 255),
    );

    let seconds = player.elapsed as u32;
    let timer = format!("{:02}:{:02}", seconds / 60, seconds % 60);
    draw_text(
        &format!(
            "CELL {:02} / {:02}     {}",
            player.cell.1 * MAZE_WIDTH + player.cell.0 + 1,
            MAZE_WIDTH * MAZE_HEIGHT,
            timer
        ),
        24.0,
        118.0,
        13.0,
        Color::from_rgba(207, 207, 201, 255),
    );

    draw_minimap(maze, player.cell);
    let center_x = screen_width() / 2.0;
    let center_y = screen_height() / 2.0;
    let crosshair = Color::from_rgba(242, 242, 235, 225);
    draw_line(
        center_x - 10.0,
        center_y,
        center_x - 3.0,
        center_y,
        1.5,
        crosshair,
    );
    draw_line(
        center_x + 3.0,
        center_y,
        center_x + 10.0,
        center_y,
        1.5,
        crosshair,
    );
    draw_line(
        center_x,
        center_y - 10.0,
        center_x,
        center_y - 3.0,
        1.5,
        crosshair,
    );
    draw_line(
        center_x,
        center_y + 3.0,
        center_x,
        center_y + 10.0,
        1.5,
        crosshair,
    );

    let footer_y = screen_height() - 39.0;
    draw_rectangle(
        0.0,
        footer_y,
        screen_width(),
        39.0,
        Color::from_rgba(7, 7, 8, 225),
    );
    draw_text(
        "W A S D  MOVE     MOUSE  LOOK     SHIFT  SPRINT     R  RESTART     ESC  PAUSE",
        24.0,
        footer_y + 25.0,
        13.0,
        Color::from_rgba(201, 201, 195, 255),
    );
}

fn draw_modal(
    title: &str,
    subtitle: &str,
    primary: &str,
    secondary: &str,
    creator_secret: bool,
    mouse: Vec2,
) -> u8 {
    draw_rectangle(
        0.0,
        0.0,
        screen_width(),
        screen_height(),
        Color::from_rgba(0, 0, 0, 190),
    );
    let width = 460.0;
    let height = if creator_secret { 400.0 } else { 330.0 };
    let x = (screen_width() - width) / 2.0;
    let y = (screen_height() - height) / 2.0;
    draw_rectangle(x, y, width, height, Color::from_rgba(14, 14, 15, 255));
    draw_rectangle_lines(
        x,
        y,
        width,
        height,
        1.0,
        Color::from_rgba(141, 141, 136, 255),
    );
    draw_text(
        if creator_secret {
            "BINARY MAZE  /  SECRET FOUND"
        } else {
            "BINARY MAZE"
        },
        x + 34.0,
        y + 44.0,
        13.0,
        Color::from_rgba(166, 166, 161, 255),
    );
    draw_text(
        title,
        x + 34.0,
        y + 105.0,
        38.0,
        Color::from_rgba(241, 241, 235, 255),
    );
    draw_text(
        subtitle,
        x + 34.0,
        y + 139.0,
        14.0,
        Color::from_rgba(169, 169, 164, 255),
    );

    if creator_secret {
        draw_rectangle(
            x + 34.0,
            y + 158.0,
            width - 68.0,
            72.0,
            Color::from_rgba(25, 25, 26, 255),
        );
        draw_rectangle_lines(
            x + 34.0,
            y + 158.0,
            width - 68.0,
            72.0,
            1.0,
            Color::from_rgba(94, 94, 89, 255),
        );
        draw_rectangle(
            x + 48.0,
            y + 168.0,
            52.0,
            52.0,
            Color::from_rgba(238, 238, 232, 255),
        );
        draw_text(
            "XR",
            x + 56.0,
            y + 203.0,
            27.0,
            Color::from_rgba(12, 12, 12, 255),
        );
        draw_text(
            "XU RUICHEN",
            x + 116.0,
            y + 188.0,
            14.0,
            Color::from_rgba(241, 241, 235, 255),
        );
        draw_text(
            "EVERY MAZE BEGINS WITH ONE BIT.",
            x + 116.0,
            y + 211.0,
            11.0,
            Color::from_rgba(171, 171, 166, 255),
        );
    }

    let (primary_y, secondary_y) = if creator_secret {
        (250.0, 316.0)
    } else {
        (178.0, 244.0)
    };
    let primary_rect = Rect::new(x + 34.0, y + primary_y, width - 68.0, 52.0);
    let secondary_rect = Rect::new(x + 34.0, y + secondary_y, width - 68.0, 48.0);
    if draw_button(primary_rect, primary, mouse, true) {
        return 1;
    }
    if draw_button(secondary_rect, secondary, mouse, true) {
        return 2;
    }
    0
}

fn draw_pause_menu(mouse: Vec2) -> u8 {
    draw_rectangle(
        0.0,
        0.0,
        screen_width(),
        screen_height(),
        Color::from_rgba(0, 0, 0, 190),
    );
    let width = 460.0;
    let height = 400.0;
    let x = (screen_width() - width) / 2.0;
    let y = (screen_height() - height) / 2.0;
    draw_rectangle(x, y, width, height, Color::from_rgba(14, 14, 15, 255));
    draw_rectangle_lines(
        x,
        y,
        width,
        height,
        1.0,
        Color::from_rgba(141, 141, 136, 255),
    );
    draw_text(
        "BINARY MAZE  /  PAUSED",
        x + 34.0,
        y + 44.0,
        13.0,
        Color::from_rgba(166, 166, 161, 255),
    );
    draw_text(
        "PAUSED",
        x + 34.0,
        y + 105.0,
        38.0,
        Color::from_rgba(241, 241, 235, 255),
    );
    draw_text(
        "Resume now, restart with a seed, or leave the game.",
        x + 34.0,
        y + 139.0,
        14.0,
        Color::from_rgba(169, 169, 164, 255),
    );

    let button_x = x + 34.0;
    let button_width = width - 68.0;
    if draw_button(
        Rect::new(button_x, y + 174.0, button_width, 48.0),
        "RESUME  /  ESC",
        mouse,
        true,
    ) {
        return 1;
    }
    if draw_button(
        Rect::new(button_x, y + 232.0, button_width, 48.0),
        "RESTART FROM SEED",
        mouse,
        true,
    ) {
        return 2;
    }
    if draw_button(
        Rect::new(button_x, y + 290.0, button_width, 48.0),
        "EXIT GAME",
        mouse,
        true,
    ) {
        return 3;
    }
    0
}

fn window_conf() -> Conf {
    Conf {
        window_title: "Binary Maze".to_owned(),
        window_width: 1180,
        window_height: 780,
        high_dpi: true,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut seed = String::new();
    let mut maze = generate_maze(&seed);
    let mut player = Player::at_start(&maze);
    let mut state = GameState::SeedEntry;
    let mut input_focused = true;
    let mut generate_armed = false;
    let mut stage_elapsed = 0.0;
    let mut build_elapsed = 0.0;

    loop {
        let frame_time = get_frame_time().min(0.05);
        match state {
            GameState::SeedEntry => {
                set_cursor_grab(false);
                show_mouse(true);
            }
            GameState::Encoding => {
                stage_elapsed += frame_time;
                if stage_elapsed >= encoding_duration(&seed) {
                    stage_elapsed = 0.0;
                    state = GameState::Algorithm;
                }
            }
            GameState::Algorithm => {
                stage_elapsed += frame_time;
                if stage_elapsed >= ALGORITHM_DURATION {
                    stage_elapsed = 0.0;
                    state = GameState::Blueprint;
                }
            }
            GameState::Blueprint => {
                stage_elapsed += frame_time;
                if stage_elapsed >= BLUEPRINT_DURATION {
                    stage_elapsed = 0.0;
                    build_elapsed = 0.0;
                    state = GameState::Generating;
                }
            }
            GameState::Generating => {
                build_elapsed += frame_time;
                if build_elapsed >= maze.build_duration() {
                    player.reset(&maze);
                    state = GameState::Playing;
                    set_cursor_grab(true);
                    show_mouse(false);
                }
            }
            GameState::Playing => {
                if is_key_pressed(KeyCode::Escape) {
                    state = GameState::Paused;
                    set_cursor_grab(false);
                    show_mouse(true);
                } else if is_key_pressed(KeyCode::I) {
                    state = GameState::SeedEntry;
                    input_focused = true;
                    generate_armed = false;
                    set_cursor_grab(false);
                    show_mouse(true);
                } else {
                    let mouse_delta = mouse_delta_position();
                    player.yaw += mouse_delta.x * 1.8;
                    player.pitch = (player.pitch + mouse_delta.y * 1.6).clamp(-0.9, 0.9);
                    if is_key_down(KeyCode::Left) {
                        player.yaw -= 1.8 * frame_time;
                    }
                    if is_key_down(KeyCode::Right) {
                        player.yaw += 1.8 * frame_time;
                    }

                    let mut forward = is_key_down(KeyCode::W) as i32 as f32
                        - is_key_down(KeyCode::S) as i32 as f32;
                    let mut strafe = is_key_down(KeyCode::D) as i32 as f32
                        - is_key_down(KeyCode::A) as i32 as f32;
                    let movement_length = (forward * forward + strafe * strafe).sqrt();
                    if movement_length > 0.0 {
                        forward /= movement_length;
                        strafe /= movement_length;
                    }
                    let sprinting =
                        is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
                    let speed = if sprinting { SPRINT_SPEED } else { WALK_SPEED };
                    let move_x = (player.yaw.sin() * forward + player.yaw.cos() * strafe)
                        * speed
                        * frame_time;
                    let move_z = (player.yaw.cos() * forward - player.yaw.sin() * strafe)
                        * speed
                        * frame_time;

                    player.x += move_x;
                    move_player(&maze, &mut player.cell, &mut player.x, &mut player.z);
                    player.z += move_z;
                    move_player(&maze, &mut player.cell, &mut player.x, &mut player.z);
                    player.elapsed += frame_time;

                    if player.cell == (MAZE_WIDTH - 1, MAZE_HEIGHT - 1) {
                        state = GameState::Won;
                        set_cursor_grab(false);
                        show_mouse(true);
                    }
                }
            }
            GameState::Paused => {
                if is_key_pressed(KeyCode::Escape) {
                    state = GameState::Playing;
                    set_cursor_grab(true);
                    show_mouse(false);
                }
            }
            GameState::Won => {}
        }

        clear_background(Color::from_rgba(8, 8, 9, 255));
        let is_analysis = matches!(
            state,
            GameState::Encoding | GameState::Algorithm | GameState::Blueprint
        );
        let is_generating = state == GameState::Generating;
        if !is_analysis {
            let (camera_position, camera_target, fovy) = if is_generating {
                (
                    vec3(0.0, 29.0, -37.0),
                    vec3(0.0, 0.0, 0.0),
                    52.0_f32.to_radians(),
                )
            } else {
                let horizontal_look = player.pitch.cos();
                (
                    vec3(player.x, 1.45, player.z),
                    vec3(
                        player.x + player.yaw.sin() * horizontal_look,
                        1.45 + player.pitch.sin(),
                        player.z + player.yaw.cos() * horizontal_look,
                    ),
                    72.0_f32.to_radians(),
                )
            };
            set_camera(&Camera3D {
                position: camera_position,
                target: camera_target,
                up: vec3(0.0, 1.0, 0.0),
                fovy,
                ..Default::default()
            });
            if is_generating {
                draw_animated_maze(&maze, build_elapsed);
            } else {
                draw_maze(&maze);
            }
            set_default_camera();
        }

        if state == GameState::Playing {
            draw_hud(&seed, &player, &maze);
        } else if state == GameState::Generating {
            let completed_blocks = maze
                .pieces
                .iter()
                .filter(|piece| build_elapsed >= piece.build_index as f32 * BUILD_STEP)
                .count();
            draw_build_overlay(
                build_elapsed,
                maze.build_duration(),
                completed_blocks,
                maze.pieces.len(),
            );
        }

        let mouse_position = mouse_position();
        let mouse = vec2(mouse_position.0, mouse_position.1);
        match state {
            GameState::SeedEntry => {
                if draw_seed_entry(&mut seed, &mut input_focused, &mut generate_armed, mouse) {
                    maze = generate_maze(&seed);
                    player.reset(&maze);
                    stage_elapsed = 0.0;
                    build_elapsed = 0.0;
                    state = GameState::Encoding;
                    set_cursor_grab(false);
                    show_mouse(true);
                }
            }
            GameState::Encoding => {
                if draw_encoding_stage(&seed, stage_elapsed) {
                    stage_elapsed = 0.0;
                    state = GameState::Algorithm;
                }
            }
            GameState::Algorithm => {
                if draw_algorithm_stage(&maze, stage_elapsed) {
                    stage_elapsed = 0.0;
                    state = GameState::Blueprint;
                }
            }
            GameState::Blueprint => {
                if draw_blueprint_stage(&maze, &seed, stage_elapsed) {
                    stage_elapsed = 0.0;
                    build_elapsed = 0.0;
                    state = GameState::Generating;
                }
            }
            GameState::Generating => {}
            GameState::Paused => {
                let action = draw_pause_menu(mouse);
                if action == 1 {
                    state = GameState::Playing;
                    set_cursor_grab(true);
                    show_mouse(false);
                } else if action == 2 {
                    state = GameState::SeedEntry;
                    input_focused = true;
                    generate_armed = false;
                    set_cursor_grab(false);
                    show_mouse(true);
                } else if action == 3 {
                    break;
                }
            }
            GameState::Won => {
                let creator_secret = is_creator_seed(&seed);
                let action = draw_modal(
                    if creator_secret {
                        "MAKER'S SEAL"
                    } else {
                        "MAZE CLEARED"
                    },
                    if creator_secret {
                        "You discovered the developer's hidden route."
                    } else {
                        "You found your way through the binary maze."
                    },
                    "EXPLORE AGAIN",
                    "CREATE A NEW MAZE",
                    creator_secret,
                    mouse,
                );
                if action == 1 {
                    maze = generate_maze(&seed);
                    player.reset(&maze);
                    state = GameState::Playing;
                    set_cursor_grab(true);
                    show_mouse(false);
                } else if action == 2 {
                    state = GameState::SeedEntry;
                    input_focused = true;
                    generate_armed = false;
                }
            }
            GameState::Playing => {}
        }

        next_frame().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[test]
    fn creator_seed_is_an_exact_match() {
        assert!(is_creator_seed("Xu Ruichen"));
        assert!(!is_creator_seed("xu ruichen"));
        assert!(!is_creator_seed("Xu Ruichen "));
    }

    #[test]
    fn seed_binary_is_msb_first_utf8() {
        assert_eq!(binary_bits("A"), vec![0, 1, 0, 0, 0, 0, 0, 1]);
        assert_eq!(binary_bits("é").len(), 16);
    }

    #[test]
    fn every_room_edge_uses_its_seed_bit_directly() {
        for seed in ["A", "SeedLink", "迷宫"] {
            let maze = generate_maze(seed);
            let seed_bits = binary_bits(seed);
            let mut seen = HashSet::new();
            let mut opened_edges = 0;
            let mut one_phase = false;
            for decision in &maze.decisions {
                assert!(seen.insert(decision.edge_index));
                assert_eq!(
                    decision.bit,
                    seed_bits[decision.edge_index % seed_bits.len()]
                );
                assert_eq!(decision.bit_offset, decision.edge_index % seed_bits.len());
                if decision.bit == 1 {
                    one_phase = true;
                } else {
                    assert!(!one_phase, "preferred openings must be tested first");
                }
                if decision.repaired {
                    assert_eq!(decision.bit, 1);
                    assert!(decision.opened);
                }
                opened_edges += usize::from(decision.opened);
            }
            assert_eq!(
                seen.len(),
                MAZE_HEIGHT * (MAZE_WIDTH - 1) + MAZE_WIDTH * (MAZE_HEIGHT - 1)
            );
            assert_eq!(opened_edges, maze.cells.len() - 1);
        }
    }

    #[test]
    fn seed_bits_have_a_strong_visible_effect_on_the_maze() {
        let all_zero = generate_maze_from_bits(vec![0]);
        let all_one = generate_maze_from_bits(vec![1]);

        assert_eq!(
            all_zero.decisions.iter().filter(|edge| edge.opened).count(),
            168
        );
        assert_eq!(
            all_one.decisions.iter().filter(|edge| edge.opened).count(),
            168
        );
        assert!(maze_edge_difference(&all_zero, &all_one) >= 100);
        assert!(maze_edge_difference(&generate_maze("A"), &generate_maze("B")) >= 50);
        assert!(maze_edge_difference(&generate_maze("Hello"), &generate_maze("World")) >= 50);
    }

    fn maze_edge_difference(left: &Maze, right: &Maze) -> usize {
        left.cells
            .iter()
            .zip(&right.cells)
            .map(|(left, right)| {
                left.open
                    .iter()
                    .zip(right.open)
                    .filter(|(left, right)| *left != right)
                    .count()
            })
            .sum::<usize>()
            / 2
    }

    #[test]
    fn algorithm_spotlights_initial_decisions_before_finishing_the_grid() {
        assert_eq!(algorithm_revealed(0.0, 100), 0);
        assert_eq!(algorithm_revealed(0.71, 100), 1);
        assert_eq!(algorithm_revealed(ALGORITHM_SPOTLIGHT_DURATION, 100), 5);
        assert_eq!(algorithm_revealed(ALGORITHM_DURATION, 100), 100);
    }

    #[test]
    fn adjacent_blocks_draw_a_shared_edge_once() {
        let left = box_edges(vec3(0.0, 0.0, 0.0), vec3(2.0, 2.0, 2.0));
        let right = box_edges(vec3(2.0, 0.0, 0.0), vec3(2.0, 2.0, 2.0));
        let unique_edges: HashSet<_> = left
            .into_iter()
            .chain(right)
            .map(|(start, end)| edge_key(start, end))
            .collect();

        assert_eq!(unique_edges.len(), 20);
    }

    #[test]
    fn maze_pieces_include_thin_wall_panels_and_a_ceiling() {
        let maze = generate_maze("panel test");
        let mut pieces = HashSet::new();
        for piece in &maze.pieces {
            assert!(pieces.insert((point_key(piece.position), point_key(piece.size))));
            assert!(piece.outlined);
            assert!(piece.size.x > 0.0 && piece.size.y > 0.0 && piece.size.z > 0.0);
            for (coordinate, grid_origin) in [
                (piece.position.x, MAZE_WIDTH as f32),
                (piece.position.z, MAZE_HEIGHT as f32),
            ] {
                let grid_coordinate = coordinate + grid_origin;
                assert!(
                    (grid_coordinate - grid_coordinate.round()).abs()
                        <= WALL_THICKNESS / 4.0 + 0.001,
                    "piece position is off-grid: {coordinate}"
                );
            }
            assert!((piece.position.y * 10.0 - (piece.position.y * 10.0).round()).abs() < 0.001);
        }
        for grid_z in 0..MAZE_HEIGHT * 2 + 1 {
            for grid_x in 0..MAZE_WIDTH * 2 + 1 {
                assert!(pieces.iter().any(|(position, _)| *position
                    == point_key(vec3(
                        maze.grid_x(grid_x),
                        -VOXEL_SIZE / 2.0,
                        maze.grid_z(grid_z),
                    ))));
            }
        }
        let ceiling_count = maze
            .pieces
            .iter()
            .filter(|piece| (piece.position.y - CEILING_Y).abs() < 0.001)
            .count();
        assert_eq!(ceiling_count, (MAZE_WIDTH * 2 + 1) * (MAZE_HEIGHT * 2 + 1));
        let wall_panels: Vec<_> = maze
            .pieces
            .iter()
            .filter(|piece| (piece.size.y - WALL_LAYERS as f32).abs() < 0.001)
            .collect();
        assert!(!wall_panels.is_empty());
        assert!(wall_panels.iter().all(|piece| {
            ((piece.size.x - WALL_THICKNESS).abs() < 0.001)
                ^ ((piece.size.z - WALL_THICKNESS).abs() < 0.001)
        }));
        assert!(maze.pieces.len() > maze.cells.len());
    }

    #[test]
    fn generated_maze_is_connected_for_varied_inputs() {
        for seed in ["", "hello", "another seed", "迷宫"] {
            let maze = generate_maze(seed);
            assert_eq!(maze.build_order.len(), maze.cells.len());
            assert_eq!(
                maze.build_order
                    .iter()
                    .copied()
                    .collect::<HashSet<_>>()
                    .len(),
                maze.cells.len()
            );
            let mut visited = vec![false; maze.cells.len()];
            let mut queue = VecDeque::new();
            queue.push_back((0_usize, 0_usize));
            visited[0] = true;

            while let Some((x, y)) = queue.pop_front() {
                for &(dx, dy, direction) in &DIRECTIONS {
                    if !maze.cell(x, y).open[direction] {
                        continue;
                    }
                    let nx = x as isize + dx;
                    let ny = y as isize + dy;
                    if nx >= 0 && ny >= 0 && nx < MAZE_WIDTH as isize && ny < MAZE_HEIGHT as isize {
                        let index = ny as usize * MAZE_WIDTH + nx as usize;
                        if !visited[index] {
                            visited[index] = true;
                            queue.push_back((nx as usize, ny as usize));
                        }
                    }
                }
            }

            assert!(
                visited.iter().all(|cell| *cell),
                "disconnected maze for {seed:?}"
            );
        }
    }

    #[test]
    fn player_starts_facing_the_first_open_route() {
        for seed in ["A", "é", "SeedLink", "迷宫"] {
            let maze = generate_maze(seed);
            let player = Player::at_start(&maze);
            assert!(maze.cell(0, 0).open[SOUTH] || maze.cell(0, 0).open[EAST]);
            let expected_yaw = if maze.cell(0, 0).open[SOUTH] {
                0.0
            } else {
                std::f32::consts::FRAC_PI_2
            };
            assert_eq!(player.yaw, expected_yaw);
        }
    }

    #[test]
    fn binary_layout_marks_walls_and_open_routes_consistently() {
        let maze = generate_maze("binary layout");
        let grid_width = MAZE_WIDTH * 2 + 1;
        let grid_height = MAZE_HEIGHT * 2 + 1;

        assert_eq!(maze.layout.len(), grid_width * grid_height);
        assert_eq!(
            maze.layout.iter().filter(|&&value| value == 0).count(),
            maze.cells.len() * 2 - 1
        );

        for grid_y in 0..grid_height {
            for grid_x in 0..grid_width {
                if grid_x == 0
                    || grid_y == 0
                    || grid_x + 1 == grid_width
                    || grid_y + 1 == grid_height
                {
                    assert_eq!(maze.layout_at(grid_x, grid_y), 1);
                }
            }
        }

        for y in 0..MAZE_HEIGHT {
            for x in 0..MAZE_WIDTH {
                let center_x = x * 2 + 1;
                let center_y = y * 2 + 1;
                assert_eq!(maze.layout_at(center_x, center_y), 0);

                for &(dx, dy, direction) in &DIRECTIONS {
                    let neighbor_x = x as isize + dx;
                    let neighbor_y = y as isize + dy;
                    if neighbor_x < 0
                        || neighbor_y < 0
                        || neighbor_x >= MAZE_WIDTH as isize
                        || neighbor_y >= MAZE_HEIGHT as isize
                    {
                        continue;
                    }

                    let passage_x = (center_x as isize + dx) as usize;
                    let passage_y = (center_y as isize + dy) as usize;
                    assert_eq!(
                        maze.layout_at(passage_x, passage_y),
                        u8::from(!maze.cell(x, y).open[direction])
                    );
                }
            }
        }
    }

    #[test]
    fn wall_geometry_uses_sheets_without_intersection_posts() {
        let maze = generate_maze("wall intersections");
        let wall_pieces: Vec<_> = maze
            .pieces
            .iter()
            .filter(|piece| piece.size.y == WALL_LAYERS as f32)
            .collect();

        assert!(!wall_pieces.is_empty());
        for piece in wall_pieces {
            assert!(
                (piece.size.x == WALL_THICKNESS && piece.size.z <= VOXEL_SIZE)
                    || (piece.size.z == WALL_THICKNESS && piece.size.x <= VOXEL_SIZE),
                "wall piece must remain a thin sheet: {:?}",
                piece.size
            );
            assert_eq!(piece.color.a, 1.0);
        }
    }

    #[test]
    fn wall_sheets_cover_every_blocked_grid_edge_and_junction() {
        let maze = generate_maze("sealed walls");
        let actual: HashSet<_> = maze
            .pieces
            .iter()
            .filter(|piece| piece.size.y == WALL_LAYERS as f32)
            .map(|piece| (point_key(piece.position), point_key(piece.size)))
            .collect();
        let mut expected = HashSet::new();

        for grid_z in 0..MAZE_HEIGHT * 2 + 1 {
            for grid_x in 0..MAZE_WIDTH * 2 + 1 {
                if maze.layout_at(grid_x, grid_z) != 1 {
                    continue;
                }

                let position = vec3(
                    maze.grid_x(grid_x),
                    WALL_LAYERS as f32 / 2.0,
                    maze.grid_z(grid_z),
                );
                if grid_x % 2 == 0 && grid_z % 2 == 0 {
                    if node_has_x_wall(&maze, grid_x, grid_z) {
                        expected.insert((
                            point_key(position),
                            point_key(vec3(VOXEL_SIZE, WALL_LAYERS as f32, WALL_THICKNESS)),
                        ));
                    }
                    if node_has_z_wall(&maze, grid_x, grid_z) {
                        expected.insert((
                            point_key(position),
                            point_key(vec3(WALL_THICKNESS, WALL_LAYERS as f32, VOXEL_SIZE)),
                        ));
                    }
                } else if grid_z % 2 == 0 {
                    expected.insert((
                        point_key(position),
                        point_key(vec3(VOXEL_SIZE, WALL_LAYERS as f32, WALL_THICKNESS)),
                    ));
                } else if grid_x % 2 == 0 {
                    expected.insert((
                        point_key(position),
                        point_key(vec3(WALL_THICKNESS, WALL_LAYERS as f32, VOXEL_SIZE)),
                    ));
                }
            }
        }

        assert_eq!(actual, expected);
    }

    #[test]
    fn first_seed_bit_controls_the_first_candidate_edge() {
        let zero_first_bit = generate_maze_from_bits(vec![0]);
        let one_first_bit = generate_maze_from_bits(vec![1]);
        let zero_edge = zero_first_bit
            .decisions
            .iter()
            .find(|decision| decision.edge_index == 0)
            .unwrap();
        let one_edge = one_first_bit
            .decisions
            .iter()
            .find(|decision| decision.edge_index == 0)
            .unwrap();

        assert_eq!(zero_edge.bit, 0);
        assert_eq!(zero_edge.from, (0, 0));
        assert_eq!(zero_edge.to, (1, 0));
        assert!(zero_edge.opened);
        assert!(!zero_edge.repaired);
        assert_eq!(one_edge.bit, 1);
        assert_eq!(one_edge.from, (0, 0));
        assert_eq!(one_edge.to, (1, 0));
        assert!(one_edge.opened);
        assert!(one_edge.repaired);
    }

    #[test]
    fn same_input_reproduces_the_same_maze() {
        let first = generate_maze("repeatable");
        let second = generate_maze("repeatable");
        assert_eq!(first.layout, second.layout);
        assert!(first
            .cells
            .iter()
            .zip(second.cells.iter())
            .all(|(a, b)| a.open == b.open));
    }
}
