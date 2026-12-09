#include "api.h"

#include <string.h>

#include <algorithm>
#include <vector>

#include "BulletCollision/BroadphaseCollision/btDbvtBroadphase.h"
#include "BulletCollision/CollisionDispatch/btCollisionDispatcher.h"
#include "BulletCollision/CollisionDispatch/btDefaultCollisionConfiguration.h"
#include "BulletCollision/CollisionShapes/btBoxShape.h"
#include "BulletCollision/CollisionShapes/btCapsuleShape.h"
#include "BulletCollision/CollisionShapes/btSphereShape.h"
#include "BulletDynamics/ConstraintSolver/btGeneric6DofSpringConstraint.h"
#include "BulletDynamics/ConstraintSolver/btSequentialImpulseConstraintSolver.h"
#include "BulletDynamics/Dynamics/btDiscreteDynamicsWorld.h"
#include "BulletDynamics/Dynamics/btRigidBody.h"
#include "LinearMath/btScalar.h"

int cmmd_bullet_version(void) { return btGetVersion(); }

struct cmmd_world {
    btDefaultCollisionConfiguration* configuration;
    btCollisionDispatcher* dispatcher;
    btDbvtBroadphase* broadphase;
    btSequentialImpulseConstraintSolver* solver;
    btDiscreteDynamicsWorld* world;
    std::vector<btCollisionShape*> shapes;
    std::vector<btRigidBody*> bodies;
    std::vector<btTypedConstraint*> joints;
};

namespace {

btTransform transform_of(const float t[7]) {
    return btTransform(btQuaternion(t[3], t[4], t[5], t[6]), btVector3(t[0], t[1], t[2]));
}

void write_transform(const btTransform& transform, float out[7]) {
    const btVector3& origin = transform.getOrigin();
    const btQuaternion rotation = transform.getRotation();
    out[0] = origin.x();
    out[1] = origin.y();
    out[2] = origin.z();
    out[3] = rotation.x();
    out[4] = rotation.y();
    out[5] = rotation.z();
    out[6] = rotation.w();
}

void write_vector(const btVector3& vector, float out[3]) {
    out[0] = vector.x();
    out[1] = vector.y();
    out[2] = vector.z();
}

}  // namespace

cmmd_world* cmmd_world_new(void) {
    cmmd_world* self = new cmmd_world();
    self->configuration = new btDefaultCollisionConfiguration();
    self->dispatcher = new btCollisionDispatcher(self->configuration);
    self->broadphase = new btDbvtBroadphase();
    self->solver = new btSequentialImpulseConstraintSolver();
    self->world = new btDiscreteDynamicsWorld(self->dispatcher, self->broadphase, self->solver,
                                              self->configuration);
    self->world->setGravity(btVector3(0, -98, 0));
    // The rows are solved by the scalar reference code: the SIMD solvers
    // are chosen by what the processor has when the program runs.
    self->world->getSolverInfo().m_solverMode &= ~SOLVER_SIMD;
    // Pairs and manifolds in an order that does not depend on addresses.
    self->world->getDispatchInfo().m_deterministicOverlappingPairs = true;
    return self;
}

void cmmd_world_free(cmmd_world* self) {
    for (size_t i = self->joints.size(); i-- > 0;) {
        self->world->removeConstraint(self->joints[i]);
        delete self->joints[i];
    }
    for (size_t i = self->bodies.size(); i-- > 0;) {
        self->world->removeRigidBody(self->bodies[i]);
        delete self->bodies[i];
    }
    for (size_t i = 0; i < self->shapes.size(); i++) {
        delete self->shapes[i];
    }
    delete self->world;
    delete self->solver;
    delete self->broadphase;
    delete self->dispatcher;
    delete self->configuration;
    delete self;
}

void cmmd_world_add_body(cmmd_world* self, int shape, const float size[3], float mass,
                         const float transform[7], int group, int mask, float linear_damping,
                         float angular_damping, float restitution, float friction, int kinematic) {
    btCollisionShape* made;
    if (shape == 0) {
        made = new btSphereShape(size[0]);
    } else if (shape == 1) {
        made = new btBoxShape(btVector3(size[0], size[1], size[2]));
    } else {
        made = new btCapsuleShape(size[0], size[1]);
    }
    self->shapes.push_back(made);
    const btScalar body_mass = kinematic ? btScalar(0) : btScalar(mass);
    btVector3 inertia(0, 0, 0);
    if (body_mass != 0) {
        made->calculateLocalInertia(body_mass, inertia);
    }
    // No motion state: the body's own world transform is read and set.
    btRigidBody::btRigidBodyConstructionInfo info(body_mass, 0, made, inertia);
    info.m_startWorldTransform = transform_of(transform);
    info.m_linearDamping = linear_damping;
    info.m_angularDamping = angular_damping;
    info.m_restitution = restitution;
    info.m_friction = friction;
    info.m_additionalDamping = true;
    btRigidBody* body = new btRigidBody(info);
    if (kinematic) {
        body->setCollisionFlags(body->getCollisionFlags() | btCollisionObject::CF_KINEMATIC_OBJECT);
    }
    body->setActivationState(DISABLE_DEACTIVATION);
    body->setUserIndex(static_cast<int>(self->bodies.size()));
    self->world->addRigidBody(body, group, mask);
    self->bodies.push_back(body);
}

void cmmd_world_add_spring(cmmd_world* self, int a, int b, const float frame[7],
                           const float limits[12], const float stiffness[6]) {
    btRigidBody* body_a = self->bodies[a];
    btRigidBody* body_b = self->bodies[b];
    const btTransform joint = transform_of(frame);
    const btTransform in_a = body_a->getWorldTransform().inverse() * joint;
    const btTransform in_b = body_b->getWorldTransform().inverse() * joint;
    btGeneric6DofSpringConstraint* spring =
        new btGeneric6DofSpringConstraint(*body_a, *body_b, in_a, in_b, true);
    spring->setUseFrameOffset(false);
    spring->setLinearLowerLimit(btVector3(limits[0], limits[1], limits[2]));
    spring->setLinearUpperLimit(btVector3(limits[3], limits[4], limits[5]));
    spring->setAngularLowerLimit(btVector3(limits[6], limits[7], limits[8]));
    spring->setAngularUpperLimit(btVector3(limits[9], limits[10], limits[11]));
    for (int axis = 0; axis < 6; axis++) {
        if (stiffness[axis] != 0) {
            spring->enableSpring(axis, true);
            spring->setStiffness(axis, stiffness[axis]);
        }
        spring->setParam(BT_CONSTRAINT_STOP_ERP, btScalar(0.475), axis);
    }
    self->world->addConstraint(spring);
    self->joints.push_back(spring);
}

void cmmd_world_set_kinematic(cmmd_world* self, int body, const float transform[7]) {
    self->bodies[body]->setWorldTransform(transform_of(transform));
}

void cmmd_world_step(cmmd_world* self, float seconds) {
    // No sub-steps: one step of the whole time.
    self->world->stepSimulation(seconds, 0, seconds);
}

void cmmd_world_get_state(const cmmd_world* self, int index, float state[CMMD_STATE_FLOATS]) {
    const btRigidBody* body = self->bodies[index];
    write_transform(body->getWorldTransform(), state);
    write_transform(body->getInterpolationWorldTransform(), state + 7);
    write_vector(body->getLinearVelocity(), state + 14);
    write_vector(body->getAngularVelocity(), state + 17);
    write_vector(body->getInterpolationLinearVelocity(), state + 20);
    write_vector(body->getInterpolationAngularVelocity(), state + 23);
}

void cmmd_world_set_state(cmmd_world* self, int index, const float state[CMMD_STATE_FLOATS]) {
    btRigidBody* body = self->bodies[index];
    body->setWorldTransform(transform_of(state));
    body->setInterpolationWorldTransform(transform_of(state + 7));
    body->setLinearVelocity(btVector3(state[14], state[15], state[16]));
    body->setAngularVelocity(btVector3(state[17], state[18], state[19]));
    body->setInterpolationLinearVelocity(btVector3(state[20], state[21], state[22]));
    body->setInterpolationAngularVelocity(btVector3(state[23], state[24], state[25]));
    body->clearForces();
}

namespace {

// One contact point as `cmmd_world_contacts` writes it.
struct Contact {
    int a;
    int b;
    btManifoldPoint point;
};

// By the two bodies: `std::stable_sort` keeps a manifold's points in
// their order.
bool contact_before(const Contact& x, const Contact& y) {
    if (x.a != y.a) {
        return x.a < y.a;
    }
    return x.b < y.b;
}

const int CONTACT_BYTES = 2 * sizeof(int) + sizeof(btManifoldPoint);

}  // namespace

int cmmd_world_contacts(const cmmd_world* self, unsigned char* contacts, int capacity) {
    std::vector<Contact> found;
    const int manifolds = self->dispatcher->getNumManifolds();
    for (int i = 0; i < manifolds; i++) {
        const btPersistentManifold* manifold = self->dispatcher->getManifoldByIndexInternal(i);
        for (int p = 0; p < manifold->getNumContacts(); p++) {
            Contact contact;
            contact.a = manifold->getBody0()->getUserIndex();
            contact.b = manifold->getBody1()->getUserIndex();
            contact.point = manifold->getContactPoint(p);
            // Nothing of this process's memory goes into the bytes.
            contact.point.m_userPersistentData = 0;
            found.push_back(contact);
        }
    }
    std::stable_sort(found.begin(), found.end(), contact_before);
    const int bytes = static_cast<int>(found.size()) * CONTACT_BYTES;
    if (bytes <= capacity) {
        for (size_t i = 0; i < found.size(); i++) {
            unsigned char* at = contacts + i * CONTACT_BYTES;
            memcpy(at, &found[i].a, sizeof(int));
            memcpy(at + sizeof(int), &found[i].b, sizeof(int));
            memcpy(at + 2 * sizeof(int), &found[i].point, sizeof(btManifoldPoint));
        }
    }
    return bytes;
}

int cmmd_world_set_contacts(cmmd_world* self, const unsigned char* contacts, int bytes) {
    if (bytes < 0 || bytes % CONTACT_BYTES != 0) {
        return 0;
    }
    const int count = bytes / CONTACT_BYTES;
    const int bodies = static_cast<int>(self->bodies.size());
    std::vector<Contact> saved(count);
    for (int i = 0; i < count; i++) {
        const unsigned char* at = contacts + i * CONTACT_BYTES;
        memcpy(&saved[i].a, at, sizeof(int));
        memcpy(&saved[i].b, at + sizeof(int), sizeof(int));
        memcpy(&saved[i].point, at + 2 * sizeof(int), sizeof(btManifoldPoint));
        saved[i].point.m_userPersistentData = 0;
        if (saved[i].a < 0 || saved[i].a >= bodies || saved[i].b < 0 || saved[i].b >= bodies) {
            return 0;
        }
    }
    // The pairs whose bounds overlap where the bodies are now get their
    // manifolds, with the points one pass finds.
    self->world->performDiscreteCollisionDetection();
    const int manifolds = self->dispatcher->getNumManifolds();
    for (int i = 0; i < manifolds; i++) {
        btPersistentManifold* manifold = self->dispatcher->getManifoldByIndexInternal(i);
        const int a = manifold->getBody0()->getUserIndex();
        const int b = manifold->getBody1()->getUserIndex();
        bool cleared = false;
        for (int c = 0; c < count; c++) {
            if (saved[c].a != a || saved[c].b != b) {
                continue;
            }
            // The points the pair had, in place of this pass's: more of
            // them, found over many steps, and the impulses that held
            // the bodies.
            if (!cleared) {
                manifold->clearManifold();
                cleared = true;
            }
            if (manifold->getNumContacts() < MANIFOLD_CACHE_SIZE) {
                manifold->addManifoldPoint(saved[c].point);
            }
        }
    }
    return 1;
}
