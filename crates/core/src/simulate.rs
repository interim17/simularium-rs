//! The "science": a seeded random walk of spheres inside a box.
//! Deliberately trivial. It stands in for the real simulariumio converters.

use crate::model::{
    AGENT_STRIDE, Agent, AgentType, Frame, SimError, SimParams, Trajectory, TrajectoryInfo,
};
use crate::rng::Rng;

/// The three agent types every generated trajectory uses.
fn default_agent_types() -> Vec<AgentType> {
    // `vec![...]` is a macro that builds a Vec from a list of values.
    // `"A".to_string()` turns a borrowed literal (`&str`) into an owned `String`.
    vec![
        AgentType {
            id: 0,
            name: "Large".to_string(),
            color: "#4cc9f0".to_string(),
            radius: 3.0,
            speed: 12.0,
        },
        AgentType {
            id: 1,
            name: "Medium".to_string(),
            color: "#f72585".to_string(),
            radius: 2.0,
            speed: 25.0,
        },
        AgentType {
            id: 2,
            name: "Small".to_string(),
            color: "#ffd166".to_string(),
            radius: 1.2,
            speed: 45.0,
        },
    ]
}

/// Runs the simulation and returns every frame.
///
/// `params: &SimParams` *borrows* the parameters: this function may read them
/// but does not take ownership, so the caller can keep using its value. This
/// ownership/borrowing system is the heart of Rust. It is how the language
/// guarantees memory safety without a garbage collector.
pub fn generate(params: &SimParams) -> Result<Trajectory, SimError> {
    // The `?` operator: if `validate()` returned `Err`, return that error from
    // *this* function right now; otherwise continue. It replaces try/catch
    // plumbing with a single character.
    params.validate()?;

    let mut rng = Rng::new(params.seed);
    let agent_types = default_agent_types();
    let half_box = params.box_size / 2.0;

    // Initial state: agents scattered uniformly through the box.
    // `0..n` is a range; `.map(|id| ...)` takes a closure (arrow function).
    let mut agents: Vec<Agent> = (0..params.agent_count)
        .map(|id| {
            // Cycle through the types: 0, 1, 2, 0, 1, 2, ...
            // Indexing needs a `usize` (the pointer-sized unsigned integer).
            let agent_type = &agent_types[id as usize % agent_types.len()];
            Agent {
                id,
                type_id: agent_type.id,
                position: [
                    rng.range(-half_box, half_box),
                    rng.range(-half_box, half_box),
                    rng.range(-half_box, half_box),
                ],
                radius: agent_type.radius,
            }
        })
        .collect();

    let mut frames = Vec::with_capacity(params.frame_count as usize);
    for frame_number in 0..params.frame_count {
        // Frame 0 is the initial state; every later frame takes one step first.
        if frame_number > 0 {
            // `iter_mut()` hands out mutable references so we can edit in place.
            for agent in agents.iter_mut() {
                let speed = agent_types[agent.type_id as usize].speed;
                let max_step = speed * params.time_step;
                for coordinate in agent.position.iter_mut() {
                    // `*coordinate` dereferences the reference to reach the f32.
                    let moved = *coordinate + rng.range(-max_step, max_step);
                    *coordinate = bounce(moved, half_box);
                }
            }
        }
        frames.push(Frame {
            frame_number,
            time: frame_number as f32 * params.time_step,
            // The frame needs its own snapshot, so copy the current state.
            agents: agents.clone(),
        });
    }

    Ok(Trajectory {
        info: TrajectoryInfo {
            core_version: crate::VERSION.to_string(),
            agent_count: params.agent_count,
            frame_count: params.frame_count,
            time_step: params.time_step,
            box_size: params.box_size,
            stride: AGENT_STRIDE as u32,
            agent_types,
        },
        frames,
    })
}

/// Reflects a coordinate off the walls at `-half_box` and `+half_box`.
fn bounce(value: f32, half_box: f32) -> f32 {
    let reflected = if value > half_box {
        2.0 * half_box - value
    } else if value < -half_box {
        -2.0 * half_box - value
    } else {
        value
    };
    // A step larger than the whole box could still land outside; clamp it.
    reflected.clamp(-half_box, half_box)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn produces_the_requested_shape() {
        let params = SimParams {
            agent_count: 7,
            frame_count: 5,
            ..SimParams::default()
        };
        // `.unwrap()` extracts the Ok value or panics. Fine in tests, avoided
        // in real code where `?` or `match` should handle the error.
        let trajectory = generate(&params).unwrap();
        assert_eq!(trajectory.frames.len(), 5);
        assert_eq!(trajectory.frames[0].agents.len(), 7);
        assert_eq!(trajectory.to_packed().frames[0].len(), 7 * AGENT_STRIDE);
    }

    #[test]
    fn is_deterministic_for_a_seed() {
        let params = SimParams::default();
        assert_eq!(generate(&params).unwrap(), generate(&params).unwrap());

        let other_seed = SimParams {
            seed: 2,
            ..SimParams::default()
        };
        assert_ne!(generate(&params).unwrap(), generate(&other_seed).unwrap());
    }

    #[test]
    fn agents_stay_inside_the_box() {
        let params = SimParams {
            box_size: 10.0,
            ..SimParams::default()
        };
        let trajectory = generate(&params).unwrap();
        for frame in &trajectory.frames {
            for agent in &frame.agents {
                for coordinate in agent.position {
                    assert!(coordinate.abs() <= 5.0, "agent {} left the box", agent.id);
                }
            }
        }
    }

    #[test]
    fn rejects_bad_input_with_a_readable_message() {
        let params = SimParams {
            agent_count: 0,
            ..SimParams::default()
        };
        let error = generate(&params).unwrap_err();
        assert_eq!(error, SimError::AgentCountOutOfRange(0));
        assert!(error.to_string().contains("agentCount"));

        let params = SimParams {
            time_step: f32::NAN,
            ..SimParams::default()
        };
        assert_eq!(
            generate(&params).unwrap_err(),
            SimError::NotPositive("timeStep")
        );
    }

    #[test]
    fn packed_trajectory_round_trips_through_json() {
        let params = SimParams {
            agent_count: 3,
            frame_count: 2,
            ..SimParams::default()
        };
        let packed = generate(&params).unwrap().to_packed();
        let json = serde_json::to_string(&packed).unwrap();
        assert!(
            json.contains("\"agentTypes\""),
            "JSON keys should be camelCase"
        );
        let back: crate::PackedTrajectory = serde_json::from_str(&json).unwrap();
        assert_eq!(back, packed);
    }
}
