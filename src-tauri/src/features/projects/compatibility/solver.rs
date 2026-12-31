//! Picks the best compatible set of mod versions with a SAT solver.
//!
//! The problem is a small partial MaxSAT instance, solved in three strictly ordered stages:
//! keep as many wanted packages as possible, then use the newest versions, then add as few extra
//! packages as possible. Each stage uses the core-guided OLL algorithm: assume every goal can be
//! met, and relax exactly one goal of each contradiction the solver finds.

use std::collections::HashMap;

use batsat::{lbool, BasicSolver, Lit, SolverInterface};

/// Identifies a candidate as `(package index, candidate index)`.
pub type CandidateRef = (usize, usize);

/// A package with `candidates` versions, ordered from most to least preferred.
#[derive(Debug, Clone)]
pub struct PackageSpec {
    pub candidates: usize,
    /// Wanted packages are kept if at all possible, others are only added when required.
    pub wanted: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Problem {
    pub packages: Vec<PackageSpec>,
    /// Candidates that can never be used.
    pub forbidden: Vec<CandidateRef>,
    /// The first candidate needs at least one of the others.
    pub requirements: Vec<(CandidateRef, Vec<CandidateRef>)>,
    /// Pairs that can't be used together.
    pub conflicts: Vec<(CandidateRef, CandidateRef)>,
}

/// Returns the chosen candidate of each package, or `None` where the package has to be left out.
///
/// # Errors
///
/// Fails only if the solver gives up, since leaving out every package is always a valid answer.
pub fn solve(problem: &Problem) -> Result<Vec<Option<usize>>, String> {
    let mut solver = Optimizer::default();

    let chosen: Vec<Vec<Lit>> =
        problem.packages.iter().map(|package| (0..package.candidates).map(|_| solver.new_lit()).collect()).collect();
    let used: Vec<Lit> = problem.packages.iter().map(|_| solver.new_lit()).collect();
    let mut newest_goals = Vec::new();

    for (candidates, &used) in chosen.iter().zip(&used) {
        // `prefix` means "one of the candidates so far is chosen"; it also rules out choosing two.
        let mut prefix: Option<Lit> = None;

        for (index, &candidate) in candidates.iter().enumerate() {
            let next = solver.new_lit();

            solver.add_clause([!candidate, next]);

            match prefix {
                Some(prefix) => {
                    solver.add_clause([!prefix, next]);
                    solver.add_clause([!prefix, !candidate]);
                    solver.add_clause([!next, prefix, candidate]);
                }
                None => solver.add_clause([!next, candidate]),
            }

            // Each position a used package falls behind its newest version violates one goal.
            if index + 1 < candidates.len() {
                let goal = solver.new_lit();
                solver.add_clause([!goal, !used, next]);
                newest_goals.push(goal);
            }

            prefix = Some(next);
        }

        match prefix {
            Some(any) => {
                solver.add_clause([!any, used]);
                solver.add_clause([!used, any]);
            }
            None => solver.add_clause([!used]),
        }
    }

    let lit = |(package, candidate): CandidateRef| chosen[package][candidate];

    for &candidate in &problem.forbidden {
        solver.add_clause([!lit(candidate)]);
    }

    for (candidate, options) in &problem.requirements {
        solver.add_clause(std::iter::once(!lit(*candidate)).chain(options.iter().map(|&option| lit(option))));
    }

    for &(a, b) in &problem.conflicts {
        solver.add_clause([!lit(a), !lit(b)]);
    }

    let (wanted, extra): (Vec<_>, Vec<_>) = used.iter().zip(&problem.packages).partition(|(_, package)| package.wanted);

    solver.optimize(wanted.into_iter().map(|(&used, _)| used).collect())?;
    solver.optimize(newest_goals)?;
    solver.optimize(extra.into_iter().map(|(&used, _)| !used).collect())?;

    Ok(chosen.iter().map(|candidates| candidates.iter().position(|&candidate| solver.is_true(candidate))).collect())
}

#[derive(Default)]
struct Optimizer {
    solver: BasicSolver,
}

impl Optimizer {
    fn new_lit(&mut self) -> Lit {
        Lit::new(self.solver.new_var_default(), true)
    }

    fn add_clause(&mut self, clause: impl IntoIterator<Item = Lit>) {
        self.solver.add_clause_reuse(&mut clause.into_iter().collect());
    }

    fn is_true(&self, lit: Lit) -> bool {
        self.solver.value_lit(lit) == lbool::TRUE
    }

    /// Satisfies as many `goals` as possible and makes that optimum a hard constraint.
    fn optimize(&mut self, mut goals: Vec<Lit>) -> Result<(), String> {
        // Maps the goal "at most n violations in this core" to the goal "at most n + 1".
        let mut relaxed: HashMap<Lit, Lit> = HashMap::new();

        loop {
            let result = self.solver.solve_limited(&goals);

            if result == lbool::TRUE {
                for goal in goals {
                    self.add_clause([goal]);
                }

                return Ok(());
            }

            if result != lbool::FALSE {
                return Err("The compatibility solver gave up".to_string());
            }

            let (core, remaining): (Vec<Lit>, Vec<Lit>) =
                goals.iter().copied().partition(|goal| self.solver.unsat_core_contains_var(goal.var()));

            if core.is_empty() {
                return Err("The compatibility rules contradict each other".to_string());
            }

            goals = remaining;
            goals.extend(core.iter().filter_map(|goal| relaxed.get(goal).copied()));

            // One goal of the core is given up; every further violation still counts.
            let violations: Vec<Lit> = core.iter().map(|&goal| !goal).collect();
            let counts = self.count_true(&violations);

            for pair in counts[1..].windows(2) {
                relaxed.insert(!pair[0], !pair[1]);
            }

            goals.extend(counts.get(1).map(|&two_or_more| !two_or_more));
        }
    }

    /// Totalizer: returns literals where the n-th is forced true if more than n `inputs` are true.
    fn count_true(&mut self, inputs: &[Lit]) -> Vec<Lit> {
        if inputs.len() <= 1 {
            return inputs.to_vec();
        }

        let (left, right) = inputs.split_at(inputs.len() / 2);
        let left = self.count_true(left);
        let right = self.count_true(right);
        let outputs: Vec<Lit> = inputs.iter().map(|_| self.new_lit()).collect();

        for a in 0..=left.len() {
            for b in 0..=right.len() {
                let Some(total) = (a + b).checked_sub(1) else { continue };
                let premises = a.checked_sub(1).map(|a| !left[a]).into_iter().chain(b.checked_sub(1).map(|b| !right[b]));
                let clause: Vec<Lit> = premises.chain([outputs[total]]).collect();

                self.add_clause(clause);
            }
        }

        for pair in outputs.windows(2) {
            self.add_clause([!pair[1], pair[0]]);
        }

        outputs
    }
}

#[cfg(test)]
mod tests {
    use rand::{rngs::StdRng, Rng, SeedableRng};

    use super::*;

    fn wanted(candidates: usize) -> PackageSpec {
        PackageSpec { candidates, wanted: true }
    }

    #[test]
    fn prefers_the_newest_versions() {
        let problem = Problem { packages: vec![wanted(3), wanted(1)], ..Problem::default() };

        assert_eq!(solve(&problem), Ok(vec![Some(0), Some(0)]));
    }

    #[test]
    fn downgrades_rather_than_removes() {
        // Package 1 only works with the oldest version of package 0.
        let problem = Problem { packages: vec![wanted(4), wanted(1)], requirements: vec![((1, 0), vec![(0, 3)])], ..Problem::default() };

        assert_eq!(solve(&problem), Ok(vec![Some(3), Some(0)]));
    }

    #[test]
    fn removes_as_little_as_possible() {
        // Package 0 conflicts with both others, so dropping it alone is best.
        let problem = Problem {
            packages: vec![wanted(1), wanted(1), wanted(1)],
            conflicts: vec![((0, 0), (1, 0)), ((0, 0), (2, 0))],
            ..Problem::default()
        };

        assert_eq!(solve(&problem), Ok(vec![None, Some(0), Some(0)]));
    }

    #[test]
    fn adds_extra_packages_only_when_required() {
        let extra = PackageSpec { candidates: 2, wanted: false };
        let mut problem = Problem { packages: vec![wanted(1), extra.clone(), extra], ..Problem::default() };
        assert_eq!(solve(&problem), Ok(vec![Some(0), None, None]));

        problem.requirements.push(((0, 0), vec![(1, 0), (1, 1)]));
        assert_eq!(solve(&problem), Ok(vec![Some(0), Some(0), None]));
    }

    #[test]
    fn matches_brute_force_on_random_problems() {
        for seed in 0..400 {
            let mut rng = StdRng::seed_from_u64(seed);
            let packages: Vec<PackageSpec> =
                (0..5).map(|_| PackageSpec { candidates: rng.gen_range(0..4), wanted: rng.gen_bool(0.8) }).collect();
            let all: Vec<CandidateRef> =
                packages.iter().enumerate().flat_map(|(index, package)| (0..package.candidates).map(move |c| (index, c))).collect();
            let mut problem = Problem { packages, ..Problem::default() };

            for &a in &all {
                if rng.gen_bool(0.1) {
                    problem.forbidden.push(a);
                }
                if rng.gen_bool(0.4) {
                    let options = all.iter().copied().filter(|b| b.0 != a.0 && rng.gen_bool(0.2)).collect();
                    problem.requirements.push((a, options));
                }
                for &b in all.iter().filter(|b| b.0 > a.0) {
                    if rng.gen_bool(0.25) {
                        problem.conflicts.push((a, b));
                    }
                }
            }

            let solution = solve(&problem).expect("the problem always has a solution");

            assert_eq!(cost(&problem, &solution), brute_force(&problem), "seed {seed}: {problem:?} -> {solution:?}");
        }
    }

    /// Removed, "versions behind" and added counts, or `None` for an invalid solution.
    fn cost(problem: &Problem, solution: &[Option<usize>]) -> Option<(usize, usize, usize)> {
        let uses = |(package, candidate): CandidateRef| solution[package] == Some(candidate);
        let valid = !problem.forbidden.iter().any(|&c| uses(c))
            && !problem.conflicts.iter().any(|&(a, b)| uses(a) && uses(b))
            && problem.requirements.iter().all(|(a, options)| !uses(*a) || options.iter().any(|&b| uses(b)));

        valid.then(|| {
            let pairs = || problem.packages.iter().zip(solution);

            (
                pairs().filter(|(package, choice)| package.wanted && choice.is_none()).count(),
                solution.iter().flatten().sum(),
                pairs().filter(|(package, choice)| !package.wanted && choice.is_some()).count(),
            )
        })
    }

    fn brute_force(problem: &Problem) -> Option<(usize, usize, usize)> {
        let mut solutions: Vec<Vec<Option<usize>>> = vec![Vec::new()];

        for package in &problem.packages {
            solutions = solutions
                .into_iter()
                .flat_map(|partial| {
                    std::iter::once(None).chain((0..package.candidates).map(Some)).map(move |choice| {
                        let mut next = partial.clone();
                        next.push(choice);
                        next
                    })
                })
                .collect();
        }

        solutions.iter().filter_map(|solution| cost(problem, solution)).min()
    }
}
